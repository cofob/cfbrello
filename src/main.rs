use cfbrello::server::{Options, clean_up, router, send_pushes, sync_google};
use clap::Parser;
use tokio::signal::unix::{SignalKind, signal};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    tracing_subscriber::fmt().with_env_filter(filter).init();
    let options = Options::parse();
    let listener = tokio::net::TcpListener::bind(options.listen).await?;
    let app = options.open()?;
    tracing::info!("listening on {} for {}", listener.local_addr()?, app.config.origin());
    if app.config.owner_sub.is_none() {
        tracing::warn!("CFBRELLO_OWNER_SUB is not set, so nobody can sign in. Sign in one time to see your ID.");
    }
    tokio::spawn(clean_up(app.clone()));
    if app.config.google.is_some() {
        tokio::spawn(sync_google(app.clone()));
    }

    if app.config.push.is_some() {
        tokio::spawn(send_pushes(app.clone()));
    }

    let shutdown = app.signal.shutdown.clone();
    let mut terminate = signal(SignalKind::terminate())?;
    axum::serve(listener, router(app))
        .with_graceful_shutdown(async move {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
            shutdown.cancel();
        })
        .await?;
    Ok(())
}
