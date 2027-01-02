use std::{process::Stdio, time::Duration};

use cfbrello::{
    app::App,
    server::{Options, router},
};
use clap::Parser;
use serde_json::json;
use tempfile::TempDir;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    net::TcpListener,
    process::{ChildStdin, ChildStdout, Command},
    sync::Mutex,
};

/// The two files of Firebase, for the mock of Google.
fn firebase(google: &str) -> (String, String) {
    use rsa::{
        PrivateKey,
        pkcs1::DecodeRsaPrivateKey,
        pkcs8::{EncodePrivateKey, LineEnding},
    };
    let key = PrivateKey::from_pkcs1_pem(include_str!("../../examples/mock_oidc.pem")).unwrap();
    let account = json!({
        "project_id": "board-push",
        "client_email": "push@example.com",
        "private_key": *key.to_pkcs8_pem(LineEnding::LF).unwrap(),
        "private_key_id": "1",
        "token_uri": format!("{google}/fcm/token"),
    });
    let app = json!({
        "project_info": { "project_number": "123", "project_id": "board-push" },
        "client": [{
            "client_info": {
                "mobilesdk_app_id": "1:123:android:1",
                "android_client_info": { "package_name": "dev.cofob.cfbrello" },
            },
            "api_key": [{ "current_key": "key" }],
        }],
    });
    (account.to_string(), app.to_string())
}

pub enum Backend {
    Server {
        app: App,
        dir: TempDir,
    },
    /// The process ends when `pipes` close.
    Worker {
        url: String,
        pipes: Mutex<(ChildStdin, Lines<BufReader<ChildStdout>>)>,
    },
}

impl Backend {
    /// Starts a backend with empty data and returns its address.
    pub async fn start(issuer: &str, google: &str, owner: &str, smtp: &str, read_only: bool) -> (String, Self) {
        if std::env::var("CFBRELLO_TEST_WORKER").is_ok() {
            return Self::worker(issuer, google, owner, read_only).await;
        }
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let url = format!("http://127.0.0.1:{port}");
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().to_str().unwrap();
        let options = ["cfbrello", "--public-url", &url, "--oidc-issuer", issuer, "--owner-sub", owner];
        let options = options.into_iter().chain(["--max-upload-mb=1", "--data-dir", data]);
        let options = options.chain(["--google-client-id=id", "--google-client-secret=secret", "--google-api", google]);
        let options = options.chain(["--smtp-url", smtp, "--mail-from", "cfbrello <board@example.com>"]);
        let files = [dir.path().join("account.json"), dir.path().join("app.json")];
        let (account, app) = firebase(google);
        std::fs::write(&files[0], account).unwrap();
        std::fs::write(&files[1], app).unwrap();
        let fcm = format!("{google}/fcm");
        let options = options.chain(["--fcm-service-account-file", files[0].to_str().unwrap()]);
        let options = options.chain(["--fcm-app-file", files[1].to_str().unwrap(), "--fcm-api", &fcm]);
        let mut options = Options::parse_from(options);
        if read_only {
            drop(options.clone().open().unwrap());
            rusqlite::Connection::open(dir.path().join("cfbrello.db"))
                .unwrap()
                .execute_batch(include_str!("frozen.sql"))
                .unwrap();
            options.read_only = true;
        }
        let app = options.open().unwrap();
        let server = router(app.clone());
        tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
        (url, Self::Server { app, dir })
    }

    async fn worker(issuer: &str, google: &str, owner: &str, read_only: bool) -> (String, Self) {
        let (account, app) = firebase(google);
        let variables = json!({
            "CFBRELLO_FCM_SERVICE_ACCOUNT": account,
            "CFBRELLO_FCM_APP": app,
            "CFBRELLO_FCM_API": format!("{google}/fcm"),
            "CFBRELLO_OIDC_ISSUER": issuer,
            "CFBRELLO_OWNER_SUB": owner,
            "CFBRELLO_GOOGLE_API": google,
            "CFBRELLO_GOOGLE_CLIENT_ID": "id",
            "CFBRELLO_GOOGLE_CLIENT_SECRET": "secret",
            "CFBRELLO_MAX_UPLOAD_MB": "1",
            "CFBRELLO_MAIL_FROM": "board@example.com",
            "READ_ONLY": if read_only { "1" } else { "0" },
        });
        let mut process = Command::new("node")
            .args(["cloudflare/test-server.mjs", &variables.to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(process.stdout.take().unwrap()).lines();
        let ready = async {
            loop {
                let line = lines.next_line().await.unwrap().expect("the Worker starts");
                if let Some(url) = line.strip_prefix("ready ") {
                    return url.to_owned();
                }
            }
        };
        let url = tokio::time::timeout(Duration::from_secs(60), ready).await.expect("the Worker starts");
        let pipes = Mutex::new((process.stdin.take().unwrap(), lines));
        (url.clone(), Self::Worker { url, pipes })
    }

    /// The number of stored files.
    pub async fn blobs(&self) -> usize {
        match self {
            Self::Server { dir, .. } => std::fs::read_dir(dir.path().join("blobs")).unwrap().count(),
            Self::Worker { pipes, .. } => {
                let (input, output) = &mut *pipes.lock().await;
                input.write_all(b"\n").await.unwrap();
                output.next_line().await.unwrap().unwrap().parse().unwrap()
            }
        }
    }

    pub async fn clean_up(&self) {
        match self {
            Self::Server { app, .. } => {
                app.maintain().await;
            }
            Self::Worker { url, .. } => {
                let answer = reqwest::get(format!("{url}/cdn-cgi/local/scheduled")).await.unwrap();
                assert!(answer.status().is_success());
            }
        }
    }
}
