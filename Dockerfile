# syntax=docker/dockerfile:1
#
# Vibe Source Server – Mini-Source für den Vibe Games Launcher.
#   docker build -t vibe-source-server .
#   docker run -p 8080:8080 -v vibe-data:/data -e PUBLIC_URL=https://games.example.org \
#     -e ADMIN_USERNAME=admin -e ADMIN_PASSWORD=… vibe-source-server
# Details: docs/SELF-HOSTING.md

# ---------- 1) Admin-UI (Svelte) ----------
FROM node:24-bookworm-slim AS admin-ui
WORKDIR /src/admin-ui
RUN npm install -g pnpm@11 --no-fund --no-audit
COPY admin-ui/package.json admin-ui/pnpm-lock.yaml ./
RUN pnpm install --frozen-lockfile
COPY admin-ui/ ./
RUN pnpm build

# ---------- 2) Server (Rust) ----------
FROM rust:1.95-bookworm AS server
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
# Die Launcher-App (Tauri) gehört nicht ins Image – Workspace-Member entfernen.
RUN sed -i '/apps\/launcher\/src-tauri/d' Cargo.toml
COPY crates/ crates/
COPY --from=admin-ui /src/admin-ui/dist admin-ui/dist
RUN --mount=type=cache,id=vibe-cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=vibe-source-server-target-bookworm,target=/src/target \
    cargo build --release -p vibe-source-server --features embed-admin-ui \
 && cp target/release/vibe-source-server /usr/local/bin/vibe-source-server

# ---------- 3) Runtime ----------
FROM debian:bookworm-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates tzdata \
 && rm -rf /var/lib/apt/lists/* \
 && groupadd --system --gid 10001 vibe \
 && useradd --system --uid 10001 --gid vibe --home-dir /data --shell /usr/sbin/nologin vibe \
 && mkdir -p /data && chown vibe:vibe /data
COPY --from=server /usr/local/bin/vibe-source-server /usr/local/bin/vibe-source-server
ENV DATA_DIR=/data \
    BIND=0.0.0.0:8080 \
    RUST_LOG=info
USER vibe
VOLUME ["/data"]
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
  CMD ["vibe-source-server", "healthcheck"]
STOPSIGNAL SIGTERM
ENTRYPOINT ["vibe-source-server"]
