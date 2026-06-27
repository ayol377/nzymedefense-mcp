# nzyme-mcp

A [Model Context Protocol](https://modelcontextprotocol.io) (MCP) server, written
in Rust, that exposes the [nzyme](https://github.com/nzymedefense/nzyme) network
defense REST API as **read-only** tools for AI assistants (Claude Desktop, Claude
Code, etc).

Ask an assistant things like *"any rogue access points in the last hour?"*,
*"show DNS queries to suspicious domains"*, or *"which taps are offline?"* and it
will query your nzyme node through these tools.

> **Read-only by design.** Every tool is an HTTP `GET`. The server never creates,
> modifies, or deletes anything in nzyme.

## Tools

| Tool | nzyme endpoint | Notes |
|------|----------------|-------|
| `ping` | `/api/ping` | Reachability check |
| `system_health` | `/api/system/health/indicators` | Node health indicators |
| `list_taps` | `/api/taps/highlevel` | Discover taps + their UUIDs/status |
| `list_wifi_networks` | `/api/dot11/networks/bssids` | Access points (BSSIDs) |
| `get_wifi_network` | `/api/dot11/networks/bssids/show/{bssid}` | One AP in detail |
| `list_wifi_ssids` | `/api/dot11/networks/ssids/names` | All SSID names seen |
| `list_wifi_clients` | `/api/dot11/clients/{connected,disconnected}` | WiFi clients |
| `get_wifi_client` | `/api/dot11/clients/show/{mac}` | One client in detail |
| `list_dns_transactions` | `/api/ethernet/dns/transactions/log` | DNS queries/responses |
| `list_ssh_sessions` | `/api/ethernet/ssh/sessions` | SSH session metadata |
| `list_socks_tunnels` | `/api/ethernet/socks/tunnels` | SOCKS proxy tunnels |
| `list_dhcp_transactions` | `/api/ethernet/dhcp/transactions` | DHCP leases/requests |
| `list_arp_packets` | `/api/ethernet/arp/packets` | ARP pairs (spoof detection) |
| `list_bluetooth_devices` | `/api/bluetooth/devices` | Bluetooth/BLE devices |
| `list_uav` | `/api/uav/uavs/organization/{org}/tenant/{tenant}` | Detected drones (Remote ID) |
| `list_alerts` | `/api/alerts` | Triggered detection alerts |
| `get_alert` | `/api/alerts/show/{uuid}` | One alert in detail |

### Common parameters

Most query tools accept:

- `minutes` — relative look-back window (default **60**).
- `named_range` — instead of `minutes`: `today`, `yesterday`, `week_to_date`,
  `month_to_date`, `all_time`.
- `taps` — `*` for all accessible taps (default), or a comma-separated list of
  tap UUIDs (get them from `list_taps`).
- `limit` / `offset` — pagination (default `25` / `0`).

Ethernet, alerts, taps and UAV endpoints are organization/tenant scoped. Set
`NZYME_ORG_ID` / `NZYME_TENANT_ID` once, or pass `organization_id` /
`tenant_id` per call.

## Configuration

All configuration is via environment variables (see [`.env.example`](.env.example)):

| Variable | Required | Default | Purpose |
|----------|----------|---------|---------|
| `NZYME_BASE_URL` | yes | — | nzyme REST API base URL, e.g. `https://nzyme.local:22900` |
| `NZYME_USERNAME` | yes | — | Service-account email |
| `NZYME_PASSWORD` | yes | — | Service-account password |
| `NZYME_ORG_ID` | no | — | Default organization UUID |
| `NZYME_TENANT_ID` | no | — | Default tenant UUID |
| `NZYME_INSECURE` | no | `true` | Accept self-signed TLS (nzyme's default cert) |
| `NZYME_MCP_TRANSPORT` | no | `stdio` | `stdio` or `http` (Streamable HTTP) |
| `NZYME_MCP_BIND` | no | `127.0.0.1:8080` | HTTP listen address (http transport only) |
| `NZYME_MCP_HTTP_PATH` | no | `/mcp` | HTTP endpoint path (http transport only) |
| `NZYME_MCP_LOG` | no | `info` | Log level (logs go to **stderr**) |

### Authentication

nzyme uses session-based auth: the server logs in with username/password at
`POST /api/system/authentication/session`, receives a session token, and sends it
as `Authorization: Bearer <token>` on every request. On a `401` it re-logs-in once
automatically.

> **The service account must have MFA disabled.** nzyme normally enforces TOTP
> MFA; this headless server cannot complete an interactive MFA challenge. Create a
> dedicated account with a **read-only role** and MFA turned off, scoped to only
> the tenant(s) you want exposed.

## Build

```bash
cargo build --release
# binary at target/release/nzyme-mcp
```

## Run / connect to an MCP host

The server speaks MCP over **stdio**. Point your MCP host at the binary and pass
the environment.

### Claude Code

```bash
claude mcp add nzyme \
  --env NZYME_BASE_URL=https://nzyme.local:22900 \
  --env NZYME_USERNAME=mcp-bot@example.com \
  --env NZYME_PASSWORD=change-me \
  --env NZYME_ORG_ID=... \
  --env NZYME_TENANT_ID=... \
  -- /absolute/path/to/target/release/nzyme-mcp
```

### Claude Desktop (`claude_desktop_config.json`)

```json
{
  "mcpServers": {
    "nzyme": {
      "command": "/absolute/path/to/target/release/nzyme-mcp",
      "env": {
        "NZYME_BASE_URL": "https://nzyme.local:22900",
        "NZYME_USERNAME": "mcp-bot@example.com",
        "NZYME_PASSWORD": "change-me",
        "NZYME_ORG_ID": "",
        "NZYME_TENANT_ID": ""
      }
    }
  }
}
```

## HTTP transport (Docker / localhost)

For a long-lived service instead of a per-host child process, run the
**Streamable HTTP** transport. Set `NZYME_MCP_TRANSPORT=http`; it listens on
`NZYME_MCP_BIND` (default `127.0.0.1:8080`) at `NZYME_MCP_HTTP_PATH` (default
`/mcp`).

```bash
NZYME_MCP_TRANSPORT=http \
NZYME_BASE_URL=https://nzyme.local:22900 \
NZYME_USERNAME=mcp-bot@example.com NZYME_PASSWORD=change-me \
./target/release/nzyme-mcp
# MCP endpoint: http://127.0.0.1:8080/mcp
```

Point an HTTP-capable MCP host at it, e.g. with Claude Code:

```bash
claude mcp add --transport http nzyme http://127.0.0.1:8080/mcp
```

### Docker

The image defaults to the HTTP transport and binds `0.0.0.0:8080` *inside* the
container; publish it to the host **loopback only**.

```bash
docker build -t nzyme-mcp .
docker run --rm --env-file .env -p 127.0.0.1:8080:8080 nzyme-mcp
# MCP endpoint: http://127.0.0.1:8080/mcp
```

Or with Compose (publishes to `127.0.0.1:8080` and reads `.env`):

```bash
docker compose up --build
```

> Binding to the host loopback (`-p 127.0.0.1:8080:8080`) keeps the endpoint off
> the network. The endpoint is unauthenticated, so do not expose it on `0.0.0.0`
> on the host — front it with a reverse proxy/auth if you need remote access.

## Smoke test (no nzyme required)

List the tools without a live node:

```bash
printf '%s\n' \
 '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"x","version":"0"}}}' \
 '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
 '{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}' \
| NZYME_BASE_URL=https://localhost NZYME_USERNAME=x NZYME_PASSWORD=y ./target/release/nzyme-mcp
```

## Security notes

- Treat the service-account credentials as secrets; prefer your MCP host's secret
  store over a committed `.env`.
- The account should be **read-only** and least-privilege — an assistant can only
  reach what the account can.
- `NZYME_INSECURE=true` disables TLS verification (needed for nzyme's default
  self-signed cert). Install a trusted cert and set it to `false` for production.
- nzyme only ever processes **unencrypted** traffic metadata; it never decrypts
  payloads. The same applies to everything surfaced here.

## License

MIT
