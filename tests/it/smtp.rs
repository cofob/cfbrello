//! A mail server that accepts everything, without encryption.

use std::sync::{Arc, Mutex};

use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

/// The mails that came, as they were sent.
#[derive(Clone, Default)]
pub struct Mails(Arc<Mutex<Vec<String>>>);

impl Mails {
    pub fn all(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }

    pub async fn serve(self, listener: TcpListener) {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let mails = self.clone();
            tokio::spawn(async move {
                let (input, mut output) = stream.into_split();
                let mut lines = BufReader::new(input).lines();
                output.write_all(b"220 test\r\n").await.unwrap();
                while let Ok(Some(line)) = lines.next_line().await {
                    let answer: &[u8] = match line.to_uppercase().split([' ', ':']).next().unwrap() {
                        "DATA" => {
                            output.write_all(b"354 go on\r\n").await.unwrap();
                            let mut mail = String::new();
                            while let Ok(Some(line)) = lines.next_line().await
                                && line != "."
                            {
                                mail += &line;
                                mail.push('\n');
                            }
                            mails.0.lock().unwrap().push(mail);
                            b"250 ok\r\n"
                        }
                        // For a test of errors.
                        "RCPT" if line.contains("nobody@") => b"550 no such person\r\n",
                        "QUIT" => b"221 bye\r\n",
                        _ => b"250 ok\r\n",
                    };
                    if output.write_all(answer).await.is_err() {
                        return;
                    }
                }
            });
        }
    }
}
