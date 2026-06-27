//! nzyme-mcp: a Model Context Protocol server exposing the nzyme network
//! defense REST API as read-only tools.
//!
//! Two transports are selected by `NZYME_MCP_TRANSPORT`:
//!   - `stdio` (default): one client over stdin/stdout, for MCP hosts that
//!     spawn the server as a child process (Claude Desktop/Code).
//!   - `http`: a Streamable-HTTP server bound to `NZYME_MCP_BIND`
//!     (default `127.0.0.1:8080`, path `NZYME_MCP_HTTP_PATH` default `/mcp`),
//!     for running as a long-lived / containerized service over localhost.

mod client;
mod config;
mod server;

use std::sync::Arc;

use anyhow::{Context, Result};
use rmcp::{
    transport::{
        stdio,
        streamable_http_server::{
            session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService,
        },
    },
    ServiceExt,
};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

use crate::{client::NzymeClient, config::Config, server::NzymeServer};

#[tokio::main]
async fn main() -> Result<()> {
    let transport = std::env::var("NZYME_MCP_TRANSPORT")
        .unwrap_or_else(|_| "stdio".to_string())
        .to_ascii_lowercase();

    // stdout is the stdio MCP transport channel, so logs go to stderr in every
    // mode to avoid corrupting the protocol stream.
    tracing_subscriber::registry()
        .with(EnvFilter::try_from_env("NZYME_MCP_LOG").unwrap_or_else(|_| EnvFilter::new("info")))
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .init();

    let cfg = Config::from_env().context("loading configuration from environment")?;
    tracing::info!(base_url = %cfg.base_url, transport = %transport, "starting nzyme-mcp");

    let client = Arc::new(NzymeClient::new(cfg).context("creating nzyme client")?);

    match transport.as_str() {
        "stdio" => serve_stdio(client).await,
        "http" | "streamable-http" => serve_http(client).await,
        other => Err(anyhow::anyhow!(
            "unknown NZYME_MCP_TRANSPORT {other:?}; expected \"stdio\" or \"http\""
        )),
    }
}

/// Serve a single client over stdin/stdout.
async fn serve_stdio(client: Arc<NzymeClient>) -> Result<()> {
    let service = NzymeServer::new(client)
        .serve(stdio())
        .await
        .context("starting MCP server over stdio")?;
    service.waiting().await.context("serving MCP requests")?;
    Ok(())
}

/// Serve many clients over a Streamable-HTTP endpoint bound to a TCP socket.
async fn serve_http(client: Arc<NzymeClient>) -> Result<()> {
    let bind = std::env::var("NZYME_MCP_BIND").unwrap_or_else(|_| "127.0.0.1:8080".to_string());
    let path = std::env::var("NZYME_MCP_HTTP_PATH").unwrap_or_else(|_| "/mcp".to_string());

    // The factory builds a fresh server per session; every instance shares the
    // same authenticated client (cheap Arc clone).
    let service = StreamableHttpService::new(
        move || Ok(NzymeServer::new(client.clone())),
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default(),
    );

    let app = axum::Router::new().nest_service(&path, service);

    let listener = tokio::net::TcpListener::bind(&bind)
        .await
        .with_context(|| format!("binding HTTP listener on {bind}"))?;
    tracing::info!(%bind, %path, "nzyme-mcp listening (streamable HTTP)");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("serving MCP requests over HTTP")?;
    Ok(())
}

/// Resolve on SIGINT (Ctrl-C) or SIGTERM (e.g. `docker stop`).
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut s) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
    tracing::info!("shutdown signal received");
}
