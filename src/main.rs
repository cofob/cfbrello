use cfbrello::server::{Options, clean_up, router, send_pushes, sync_google};
use clap::Parser;
use tokio::signal::unix::{SignalKind, signal};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut options = Options::parse();
    if let Some(command) = options.command.take() {
        return command.run().await;
    }
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    tracing_subscriber::fmt().with_env_filter(filter).init();
    let listener = tokio::net::TcpListener::bind(options.listen).await?;
    let mut terminate = signal(SignalKind::terminate())?;
    let app = options.open()?;
    tracing::info!("listening on {} for {}", listener.local_addr()?, app.config.origin());
    if app.config.owner_sub.is_none() {
        tracing::warn!("CFBRELLO_OWNER_SUB is not set, so nobody can sign in. Sign in one time to see your ID.");
    }
    let mut jobs = tokio::task::JoinSet::new();
    if !app.db.is_read_only() {
        jobs.spawn(clean_up(app.clone()));
        if app.config.google.is_some() {
            jobs.spawn(sync_google(app.clone()));
        }
        if app.config.push.is_some() {
            jobs.spawn(send_pushes(app.clone()));
        }
    }

    let shutdown = app.signal.shutdown.clone();
    let stop = shutdown.clone();
    let result = axum::serve(listener, router(app))
        .with_graceful_shutdown(async move {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
            stop.cancel();
        })
        .await;
    shutdown.cancel();
    while let Some(joined) = jobs.join_next().await {
        if let Err(error) = joined {
            tracing::error!("background job failed: {error}");
        }
    }
    result?;
    Ok(())
}
