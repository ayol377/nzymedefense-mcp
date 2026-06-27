//! nzyme-mcp: a Model Context Protocol server over stdio that exposes the
//! nzyme network defense REST API as read-only tools.

mod client;
mod config;
mod server;

use std::sync::Arc;

use anyhow::{Context, Result};
use rmcp::{transport::stdio, ServiceExt};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

use crate::{client::NzymeClient, config::Config, server::NzymeServer};

#[tokio::main]
async fn main() -> Result<()> {
    // IMPORTANT: stdout is the MCP transport channel. All logging goes to stderr.
    tracing_subscriber::registry()
        .with(EnvFilter::try_from_env("NZYME_MCP_LOG").unwrap_or_else(|_| EnvFilter::new("info")))
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .init();

    let cfg = Config::from_env().context("loading configuration from environment")?;
    tracing::info!(base_url = %cfg.base_url, "starting nzyme-mcp");

    let client = Arc::new(NzymeClient::new(cfg).context("creating nzyme client")?);
    let service = NzymeServer::new(client)
        .serve(stdio())
        .await
        .context("starting MCP server over stdio")?;

    service.waiting().await.context("serving MCP requests")?;
    Ok(())
}
