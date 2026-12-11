//! Serving with graceful shutdown: on the shutdown signal the server stops accepting new
//! connections, lets in-flight requests finish, and gives up after `grace`.

use std::future::Future;
use std::time::Duration;

use axum::Router;
use tokio::net::TcpListener;
use tokio::sync::watch;

#[derive(Debug, PartialEq, Eq)]
pub enum ShutdownOutcome {
    /// Every in-flight request finished within the grace period.
    Graceful,
    /// The grace period ran out; remaining connections were dropped.
    TimedOut,
}

pub async fn serve(
    listener: TcpListener,
    router: Router,
    shutdown: impl Future<Output = ()> + Send + 'static,
    grace: Duration,
) -> std::io::Result<ShutdownOutcome> {
    let (stop_tx, stop_rx) = watch::channel(false);
    tokio::spawn(async move {
        shutdown.await;
        // Fails only if the server already ended; nothing to do then.
        let _ = stop_tx.send(true);
    });

    let mut graceful_rx = stop_rx.clone();
    // The TCP peer address reaches handlers as `ConnectInfo` (sign-in rate limit).
    let service = router.into_make_service_with_connect_info::<std::net::SocketAddr>();
    let server = axum::serve(listener, service).with_graceful_shutdown(async move {
        let _ = graceful_rx.wait_for(|stopping| *stopping).await;
    });

    let mut deadline_rx = stop_rx;
    let deadline = async move {
        if deadline_rx.wait_for(|stopping| *stopping).await.is_ok() {
            tokio::time::sleep(grace).await;
        } else {
            std::future::pending::<()>().await;
        }
    };

    tokio::select! {
        result = async { server.await } => result.map(|()| ShutdownOutcome::Graceful),
        () = deadline => {
            tracing::warn!(grace_seconds = grace.as_secs(), "shutdown grace period ran out");
            Ok(ShutdownOutcome::TimedOut)
        }
    }
}
