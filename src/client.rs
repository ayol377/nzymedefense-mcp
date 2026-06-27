//! Thin async HTTP client for the nzyme REST API.
//!
//! Auth model (MFA-disabled service account):
//!   POST /api/system/authentication/session {username,password} -> 201 {token}
//! The returned `token` is the session id, sent on every subsequent request as
//! `Authorization: Bearer <token>`. On a 401 we transparently re-login once.

use anyhow::{anyhow, bail, Context, Result};
use reqwest::{Client, StatusCode};
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::RwLock;

use crate::config::Config;

#[derive(Deserialize)]
struct SessionTokenResponse {
    token: String,
}

pub struct NzymeClient {
    http: Client,
    cfg: Config,
    token: RwLock<Option<String>>,
}

impl NzymeClient {
    pub fn new(cfg: Config) -> Result<Self> {
        let http = Client::builder()
            .danger_accept_invalid_certs(cfg.insecure_tls)
            .user_agent(concat!("nzyme-mcp/", env!("CARGO_PKG_VERSION")))
            .build()
            .context("building HTTP client")?;
        Ok(Self {
            http,
            cfg,
            token: RwLock::new(None),
        })
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.cfg.base_url, path)
    }

    /// Authenticate and cache the session token.
    async fn login(&self) -> Result<String> {
        let resp = self
            .http
            .post(self.url("/api/system/authentication/session"))
            .json(&serde_json::json!({
                "username": self.cfg.username,
                "password": self.cfg.password,
            }))
            .send()
            .await
            .context("sending login request")?;

        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            bail!(
                "nzyme login failed ({status}). Check NZYME_USERNAME/NZYME_PASSWORD and that \
                 the account has MFA disabled. Response: {body}"
            );
        }

        let parsed: SessionTokenResponse = resp
            .json()
            .await
            .context("parsing session token response")?;

        let mut guard = self.token.write().await;
        *guard = Some(parsed.token.clone());
        Ok(parsed.token)
    }

    async fn current_token(&self) -> Result<String> {
        if let Some(t) = self.token.read().await.clone() {
            return Ok(t);
        }
        self.login().await
    }

    /// GET a JSON resource, injecting auth and retrying once after re-login on 401.
    pub async fn get_json(&self, path: &str, query: &[(&str, String)]) -> Result<Value> {
        // Drop empty-valued params so we never send e.g. `taps=`.
        let query: Vec<&(&str, String)> = query.iter().filter(|(_, v)| !v.is_empty()).collect();

        let mut token = self.current_token().await?;

        for attempt in 0..2 {
            let resp = self
                .http
                .get(self.url(path))
                .bearer_auth(&token)
                .query(&query)
                .send()
                .await
                .with_context(|| format!("GET {path}"))?;

            match resp.status() {
                StatusCode::UNAUTHORIZED if attempt == 0 => {
                    // Session expired/invalid: force a fresh login and retry once.
                    token = self.login().await?;
                    continue;
                }
                s if s.is_success() => {
                    return resp
                        .json()
                        .await
                        .with_context(|| format!("parsing JSON from {path}"));
                }
                s => {
                    let body = resp.text().await.unwrap_or_default();
                    return Err(anyhow!("nzyme returned {s} for GET {path}: {body}"));
                }
            }
        }
        unreachable!("retry loop always returns")
    }
}
