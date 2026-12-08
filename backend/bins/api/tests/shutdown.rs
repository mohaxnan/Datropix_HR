//! Graceful shutdown over a real TCP socket.

// The slow probe route tests the server, it is not an API route (T-0031 route lint).
#![allow(clippy::disallowed_methods)]

mod common;

use std::time::Duration;

use api::server::{ShutdownOutcome, serve};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[tokio::test]
async fn serves_requests_then_stops_gracefully_on_signal() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(serve(
        listener,
        common::app(),
        async move {
            let _ = stop_rx.await;
        },
        Duration::from_secs(5),
    ));

    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream
        .write_all(b"GET /openapi.json HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();
    assert!(
        response.starts_with("HTTP/1.1 200"),
        "unexpected response: {response}"
    );
    assert!(response.contains("\"title\":\"Datropix HR API\""));

    stop_tx.send(()).unwrap();
    let outcome = tokio::time::timeout(Duration::from_secs(5), server)
        .await
        .expect("server stopped in time")
        .expect("server task did not panic")
        .expect("server returned no IO error");
    assert_eq!(outcome, ShutdownOutcome::Graceful);
}

#[tokio::test]
async fn gives_up_after_the_grace_period_when_a_connection_stays_busy() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    async fn slow() -> &'static str {
        tokio::time::sleep(Duration::from_secs(30)).await;
        "too late"
    }
    let router =
        api::middleware::apply(axum::Router::new().route("/slow", axum::routing::get(slow)));
    let server = tokio::spawn(serve(
        listener,
        router,
        async move {
            let _ = stop_rx.await;
        },
        Duration::from_millis(200),
    ));

    // An in-flight slow request keeps the connection busy, so graceful shutdown cannot finish.
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream
        .write_all(b"GET /slow HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;

    stop_tx.send(()).unwrap();
    let outcome = tokio::time::timeout(Duration::from_secs(5), server)
        .await
        .expect("server stopped in time")
        .expect("server task did not panic")
        .expect("server returned no IO error");
    assert_eq!(outcome, ShutdownOutcome::TimedOut);
    drop(stream);
}
