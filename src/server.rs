//! MCP server exposing a curated, read-only slice of the nzyme REST API.
//!
//! Design notes:
//! - All tools are GET-only. Nothing here mutates nzyme state.
//! - nzyme's JAX-RS layer ignores query parameters it doesn't map, so it is safe
//!   to send a generous common param set (time_range/taps/limit/offset) to every
//!   endpoint; unused ones are dropped server-side.
//! - `time_range` is a URL-encoded JSON object; see `time_range()`.
//! - `taps` is `*` (all accessible taps) or a comma-separated UUID list.

use std::sync::Arc;

use rmcp::{
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::*,
    schemars, tool, tool_handler, tool_router,
    ErrorData as McpError, ServerHandler,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::client::NzymeClient;

#[derive(Clone)]
pub struct NzymeServer {
    client: Arc<NzymeClient>,
    tool_router: ToolRouter<Self>,
}

// ---------------------------------------------------------------------------
// Shared parameter shapes
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct TimeTapPage {
    /// Relative look-back window in minutes (default 60). Ignored if `named_range` is set.
    pub minutes: Option<u32>,
    /// Named range instead of `minutes`: today | yesterday | week_to_date | month_to_date | all_time.
    pub named_range: Option<String>,
    /// Tap selector: "*" for all accessible taps (default), or comma-separated tap UUIDs.
    pub taps: Option<String>,
    /// Maximum rows to return (default 25).
    pub limit: Option<u32>,
    /// Row offset for pagination (default 0).
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ScopedTimeTapPage {
    /// Organization UUID. Falls back to NZYME_ORG_ID if omitted.
    pub organization_id: Option<String>,
    /// Tenant UUID. Falls back to NZYME_TENANT_ID if omitted.
    pub tenant_id: Option<String>,
    /// Relative look-back window in minutes (default 60). Ignored if `named_range` is set.
    pub minutes: Option<u32>,
    /// Named range: today | yesterday | week_to_date | month_to_date | all_time.
    pub named_range: Option<String>,
    /// Tap selector: "*" (default) or comma-separated tap UUIDs.
    pub taps: Option<String>,
    /// Maximum rows (default 25).
    pub limit: Option<u32>,
    /// Row offset (default 0).
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ScopeOnly {
    /// Organization UUID. Falls back to NZYME_ORG_ID if omitted.
    pub organization_id: Option<String>,
    /// Tenant UUID. Falls back to NZYME_TENANT_ID if omitted.
    pub tenant_id: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct BssidArgs {
    /// BSSID (access point MAC), e.g. "a1:b2:c3:d4:e5:f6".
    pub bssid: String,
    /// Relative window in minutes (default 60). Ignored if `named_range` set.
    pub minutes: Option<u32>,
    /// Named range: today | yesterday | week_to_date | month_to_date | all_time.
    pub named_range: Option<String>,
    /// Tap selector: "*" (default) or comma-separated tap UUIDs.
    pub taps: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct MacArgs {
    /// Device MAC address.
    pub mac: String,
    /// Tap selector: "*" (default) or comma-separated tap UUIDs.
    pub taps: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct WifiClientsArgs {
    /// true = currently-connected clients (default), false = disconnected clients.
    pub connected: Option<bool>,
    /// Relative window in minutes (default 60). Ignored if `named_range` set.
    pub minutes: Option<u32>,
    /// Named range: today | yesterday | week_to_date | month_to_date | all_time.
    pub named_range: Option<String>,
    /// Tap selector: "*" (default) or comma-separated tap UUIDs.
    pub taps: Option<String>,
    /// Maximum rows (default 25).
    pub limit: Option<u32>,
    /// Row offset (default 0).
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct AlertsArgs {
    /// Organization UUID. Falls back to NZYME_ORG_ID if omitted.
    pub organization_id: Option<String>,
    /// Tenant UUID. Falls back to NZYME_TENANT_ID if omitted.
    pub tenant_id: Option<String>,
    /// Optional subsystem filter: dot11 | bluetooth | ethernet | uav | etc.
    pub subsystem: Option<String>,
    /// Maximum rows (default 25).
    pub limit: Option<u32>,
    /// Row offset (default 0).
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct UuidArg {
    /// Resource UUID.
    pub uuid: String,
}

// ---------------------------------------------------------------------------
// Tools
// ---------------------------------------------------------------------------

#[tool_router]
impl NzymeServer {
    pub fn new(client: Arc<NzymeClient>) -> Self {
        Self {
            client,
            tool_router: Self::tool_router(),
        }
    }

    // -- System -------------------------------------------------------------

    #[tool(description = "Health check: confirms the nzyme node is reachable. Returns a pong.")]
    async fn ping(&self) -> Result<CallToolResult, McpError> {
        self.get("/api/ping", &[]).await
    }

    #[tool(
        description = "System health indicators (database, taps, clock, etc) and their status levels."
    )]
    async fn system_health(&self) -> Result<CallToolResult, McpError> {
        self.get("/api/system/health/indicators", &[]).await
    }

    #[tool(
        description = "List all taps (sensors) with high-level status: online/offline, last report, \
                       throughput, location. Use this first to discover tap UUIDs for the `taps` param."
    )]
    async fn list_taps(
        &self,
        Parameters(a): Parameters<ScopeOnly>,
    ) -> Result<CallToolResult, McpError> {
        let q = self.scope(a.organization_id, a.tenant_id)?;
        self.get("/api/taps/highlevel", &q).await
    }

    // -- WiFi (802.11) ------------------------------------------------------

    #[tool(
        description = "List observed WiFi networks (BSSIDs / access points) with signal, security, \
                       SSIDs advertised, and channels."
    )]
    async fn list_wifi_networks(
        &self,
        Parameters(a): Parameters<TimeTapPage>,
    ) -> Result<CallToolResult, McpError> {
        let q = qb()
            .time(a.minutes, a.named_range)
            .taps(a.taps)
            .page(a.limit, a.offset)
            .build();
        self.get("/api/dot11/networks/bssids", &q).await
    }

    #[tool(description = "Details for one WiFi access point by BSSID: SSIDs, signal, channels, fingerprints.")]
    async fn get_wifi_network(
        &self,
        Parameters(a): Parameters<BssidArgs>,
    ) -> Result<CallToolResult, McpError> {
        let path = format!("/api/dot11/networks/bssids/show/{}", a.bssid);
        let q = qb().time(a.minutes, a.named_range).taps(a.taps).build();
        self.get(&path, &q).await
    }

    #[tool(description = "List all SSID names seen across monitored WiFi networks.")]
    async fn list_wifi_ssids(
        &self,
        Parameters(a): Parameters<ScopeOnly>,
    ) -> Result<CallToolResult, McpError> {
        let q = self.scope(a.organization_id, a.tenant_id)?;
        self.get("/api/dot11/networks/ssids/names", &q).await
    }

    #[tool(
        description = "List WiFi clients. `connected=true` (default) for currently-associated clients, \
                       `connected=false` for disconnected/probing clients."
    )]
    async fn list_wifi_clients(
        &self,
        Parameters(a): Parameters<WifiClientsArgs>,
    ) -> Result<CallToolResult, McpError> {
        let path = if a.connected.unwrap_or(true) {
            "/api/dot11/clients/connected"
        } else {
            "/api/dot11/clients/disconnected"
        };
        let q = qb()
            .time(a.minutes, a.named_range)
            .taps(a.taps)
            .page(a.limit, a.offset)
            .build();
        self.get(path, &q).await
    }

    #[tool(description = "Details for one WiFi client by MAC: probe requests, connections, signal history.")]
    async fn get_wifi_client(
        &self,
        Parameters(a): Parameters<MacArgs>,
    ) -> Result<CallToolResult, McpError> {
        let path = format!("/api/dot11/clients/show/{}", a.mac);
        let q = qb().taps(a.taps).build();
        self.get(&path, &q).await
    }

    // -- Ethernet (L3/L4 metadata) -----------------------------------------

    #[tool(description = "DNS transaction log: queries and responses observed on the wire.")]
    async fn list_dns_transactions(
        &self,
        Parameters(a): Parameters<ScopedTimeTapPage>,
    ) -> Result<CallToolResult, McpError> {
        self.scoped_list("/api/ethernet/dns/transactions/log", a).await
    }

    #[tool(description = "SSH sessions observed (metadata only; nzyme never decrypts): endpoints, versions, timing.")]
    async fn list_ssh_sessions(
        &self,
        Parameters(a): Parameters<ScopedTimeTapPage>,
    ) -> Result<CallToolResult, McpError> {
        self.scoped_list("/api/ethernet/ssh/sessions", a).await
    }

    #[tool(description = "SOCKS proxy tunnels observed: endpoints, auth method, timing.")]
    async fn list_socks_tunnels(
        &self,
        Parameters(a): Parameters<ScopedTimeTapPage>,
    ) -> Result<CallToolResult, McpError> {
        self.scoped_list("/api/ethernet/socks/tunnels", a).await
    }

    #[tool(description = "DHCP transactions observed: leases, requests, offers per client.")]
    async fn list_dhcp_transactions(
        &self,
        Parameters(a): Parameters<ScopedTimeTapPage>,
    ) -> Result<CallToolResult, McpError> {
        self.scoped_list("/api/ethernet/dhcp/transactions", a).await
    }

    #[tool(description = "ARP packets observed: requester/responder MAC+IP pairs (useful for spoofing detection).")]
    async fn list_arp_packets(
        &self,
        Parameters(a): Parameters<ScopedTimeTapPage>,
    ) -> Result<CallToolResult, McpError> {
        self.scoped_list("/api/ethernet/arp/packets", a).await
    }

    // -- Bluetooth ----------------------------------------------------------

    #[tool(description = "Bluetooth/BLE devices observed: name, vendor, RSSI, classification.")]
    async fn list_bluetooth_devices(
        &self,
        Parameters(a): Parameters<TimeTapPage>,
    ) -> Result<CallToolResult, McpError> {
        let q = qb()
            .time(a.minutes, a.named_range)
            .taps(a.taps)
            .page(a.limit, a.offset)
            .build();
        self.get("/api/bluetooth/devices", &q).await
    }

    // -- UAV (drones) -------------------------------------------------------

    #[tool(description = "Detected UAVs / drones (Remote ID): operator, model, position, classification.")]
    async fn list_uav(
        &self,
        Parameters(a): Parameters<ScopedTimeTapPage>,
    ) -> Result<CallToolResult, McpError> {
        let (org, tenant) = self.resolve_scope(a.organization_id.clone(), a.tenant_id.clone())?;
        let path = format!("/api/uav/uavs/organization/{org}/tenant/{tenant}");
        let q = qb()
            .time(a.minutes, a.named_range)
            .taps(a.taps)
            .page(a.limit, a.offset)
            .build();
        self.get(&path, &q).await
    }

    // -- Alerts / detections ------------------------------------------------

    #[tool(description = "List detection alerts (triggered detections) for the org/tenant, newest first.")]
    async fn list_alerts(
        &self,
        Parameters(a): Parameters<AlertsArgs>,
    ) -> Result<CallToolResult, McpError> {
        let (org, tenant) = self.resolve_scope(a.organization_id, a.tenant_id)?;
        let mut q = vec![
            ("organization_id", org),
            ("tenant_id", tenant),
            ("limit", a.limit.unwrap_or(25).to_string()),
            ("offset", a.offset.unwrap_or(0).to_string()),
        ];
        if let Some(s) = a.subsystem.filter(|s| !s.is_empty()) {
            q.push(("subsystem", s));
        }
        self.get("/api/alerts", &q).await
    }

    #[tool(description = "Full detail for one detection alert by UUID.")]
    async fn get_alert(
        &self,
        Parameters(a): Parameters<UuidArg>,
    ) -> Result<CallToolResult, McpError> {
        let path = format!("/api/alerts/show/{}", a.uuid);
        self.get(&path, &[]).await
    }
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

impl NzymeServer {
    /// Issue the GET and wrap the JSON body as a tool result.
    async fn get(&self, path: &str, query: &[(&str, String)]) -> Result<CallToolResult, McpError> {
        match self.client.get_json(path, query).await {
            Ok(v) => Ok(ok_json(&v)),
            Err(e) => Err(McpError::internal_error(format!("{e:#}"), None)),
        }
    }

    /// Common org/tenant + time/taps/page list against a scoped endpoint.
    async fn scoped_list(
        &self,
        path: &str,
        a: ScopedTimeTapPage,
    ) -> Result<CallToolResult, McpError> {
        let (org, tenant) = self.resolve_scope(a.organization_id, a.tenant_id)?;
        let q = qb()
            .pair("organization_id", org)
            .pair("tenant_id", tenant)
            .time(a.minutes, a.named_range)
            .taps(a.taps)
            .page(a.limit, a.offset)
            .build();
        self.get(path, &q).await
    }

    /// org/tenant as a query-param vec, erroring if neither arg nor env default exists.
    fn scope(
        &self,
        org: Option<String>,
        tenant: Option<String>,
    ) -> Result<Vec<(&'static str, String)>, McpError> {
        let (org, tenant) = self.resolve_scope(org, tenant)?;
        Ok(vec![("organization_id", org), ("tenant_id", tenant)])
    }

    fn resolve_scope(
        &self,
        org: Option<String>,
        tenant: Option<String>,
    ) -> Result<(String, String), McpError> {
        let cfg = self.client.config();
        let org = org
            .filter(|s| !s.is_empty())
            .or_else(|| cfg.organization_id.clone())
            .ok_or_else(|| {
                McpError::invalid_params(
                    "organization_id required: pass it or set NZYME_ORG_ID",
                    None,
                )
            })?;
        let tenant = tenant
            .filter(|s| !s.is_empty())
            .or_else(|| cfg.tenant_id.clone())
            .ok_or_else(|| {
                McpError::invalid_params("tenant_id required: pass it or set NZYME_TENANT_ID", None)
            })?;
        Ok((org, tenant))
    }
}

fn ok_json(v: &Value) -> CallToolResult {
    let text = serde_json::to_string_pretty(v).unwrap_or_else(|_| v.to_string());
    CallToolResult::success(vec![Content::text(text)])
}

// -- tiny query builder -----------------------------------------------------

struct QueryBuilder {
    q: Vec<(&'static str, String)>,
}

fn qb() -> QueryBuilder {
    QueryBuilder { q: Vec::new() }
}

impl QueryBuilder {
    fn pair(mut self, k: &'static str, v: String) -> Self {
        self.q.push((k, v));
        self
    }

    fn time(mut self, minutes: Option<u32>, named: Option<String>) -> Self {
        self.q.push(("time_range", time_range(minutes, named)));
        self
    }

    fn taps(mut self, taps: Option<String>) -> Self {
        let v = taps.filter(|s| !s.is_empty()).unwrap_or_else(|| "*".to_string());
        self.q.push(("taps", v));
        self
    }

    fn page(mut self, limit: Option<u32>, offset: Option<u32>) -> Self {
        self.q.push(("limit", limit.unwrap_or(25).to_string()));
        self.q.push(("offset", offset.unwrap_or(0).to_string()));
        self
    }

    fn build(self) -> Vec<(&'static str, String)> {
        self.q
    }
}

/// Build nzyme's `time_range` JSON value (URL-encoding handled by reqwest).
fn time_range(minutes: Option<u32>, named: Option<String>) -> String {
    match named.filter(|s| !s.is_empty()) {
        Some(name) => json!({ "type": "named", "name": name }).to_string(),
        None => json!({ "type": "relative", "minutes": minutes.unwrap_or(60) }).to_string(),
    }
}

// ---------------------------------------------------------------------------
// Server handler
// ---------------------------------------------------------------------------

#[tool_handler]
impl ServerHandler for NzymeServer {
    fn get_info(&self) -> ServerInfo {
        ServerInfo {
            protocol_version: ProtocolVersion::V_2024_11_05,
            capabilities: ServerCapabilities::builder().enable_tools().build(),
            server_info: Implementation {
                name: "nzyme-mcp".to_string(),
                version: env!("CARGO_PKG_VERSION").to_string(),
                ..Default::default()
            },
            instructions: Some(
                "Read-only access to a nzyme network defense node. Discover sensors with \
                 `list_taps`, then query WiFi (networks/clients/ssids), Ethernet metadata \
                 (dns/ssh/socks/dhcp/arp), Bluetooth, UAVs, and detection alerts. Time windows \
                 default to the last 60 minutes; pass `minutes` or `named_range` to widen. The \
                 `taps` param defaults to all accessible taps."
                    .to_string(),
            ),
            ..Default::default()
        }
    }
}
