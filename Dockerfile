# ---- build stage ------------------------------------------------------------
FROM rust:1-bookworm AS build
WORKDIR /app

COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release --locked

# ---- runtime stage ----------------------------------------------------------
FROM debian:bookworm-slim AS runtime

# ca-certificates is only needed once you point at a node with a trusted TLS
# cert (NZYME_INSECURE=false); harmless otherwise.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*

# Run as an unprivileged user.
RUN useradd --system --uid 10001 --user-group --no-create-home nzyme

COPY --from=build /app/target/release/nzyme-mcp /usr/local/bin/nzyme-mcp
USER nzyme

# Default to the HTTP transport. Bind to 0.0.0.0 *inside* the container so a
# published port works; restrict host exposure with `-p 127.0.0.1:8080:8080`.
ENV NZYME_MCP_TRANSPORT=http \
    NZYME_MCP_BIND=0.0.0.0:8080 \
    NZYME_MCP_HTTP_PATH=/mcp \
    NZYME_MCP_LOG=info

EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/nzyme-mcp"]
