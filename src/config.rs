//! Runtime configuration, sourced entirely from environment variables so the
//! server can run headless under an MCP host (Claude Desktop/Code, etc).

use anyhow::{anyhow, Context, Result};

#[derive(Clone, Debug)]
pub struct Config {
    /// Base URL of the nzyme node REST API, e.g. `https://nzyme.local:22900`.
    pub base_url: String,
    /// Service-account email/username. nzyme authenticates by email.
    pub username: String,
    /// Service-account password.
    pub password: String,
    /// Default organization UUID used by org/tenant-scoped endpoints
    /// (ethernet, alerts, taps). Optional; tools may override.
    pub organization_id: Option<String>,
    /// Default tenant UUID. Optional; tools may override.
    pub tenant_id: Option<String>,
    /// Accept self-signed / invalid TLS certs. nzyme ships a self-signed cert
    /// by default, so this defaults to `true`. Set NZYME_INSECURE=false once
    /// you install a trusted certificate.
    pub insecure_tls: bool,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let base_url = env_required("NZYME_BASE_URL")?
            .trim_end_matches('/')
            .to_string();
        let username = env_required("NZYME_USERNAME")?;
        let password = env_required("NZYME_PASSWORD")?;

        Ok(Config {
            base_url,
            username,
            password,
            organization_id: env_opt("NZYME_ORG_ID"),
            tenant_id: env_opt("NZYME_TENANT_ID"),
            insecure_tls: env_bool("NZYME_INSECURE", true),
        })
    }
}

fn env_required(key: &str) -> Result<String> {
    let v = std::env::var(key)
        .with_context(|| format!("required environment variable {key} is not set"))?;
    if v.trim().is_empty() {
        return Err(anyhow!("environment variable {key} is empty"));
    }
    Ok(v)
}

fn env_opt(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.trim().is_empty())
}

fn env_bool(key: &str, default: bool) -> bool {
    match std::env::var(key) {
        Ok(v) => matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"),
        Err(_) => default,
    }
}
