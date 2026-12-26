FROM node:22-slim AS web-builder
ENV NEXT_TELEMETRY_DISABLED=1
WORKDIR /web
COPY web/ ./
RUN npm ci --no-audit --no-fund && npm run build && mv out /out && rm -rf /web/node_modules /web/.next /root/.npm

FROM rust:1-slim-bookworm AS rust-builder
WORKDIR /app
RUN apt-get update && apt-get install -y --no-install-recommends pkg-config ca-certificates && rm -rf /var/lib/apt/lists/*
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY fixtures ./fixtures
COPY examples/drishtibook/main.rs ./examples/drishtibook/main.rs
ENV CARGO_BUILD_JOBS=1
ENV CARGO_PROFILE_RELEASE_OPT_LEVEL=2
ENV CARGO_PROFILE_RELEASE_LTO=false
ENV CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
RUN cargo build --release --bin bulbul-safe --example drishtibook \
    && mkdir -p /out-bin \
    && cp target/release/bulbul-safe target/release/examples/drishtibook /out-bin/ \
    && rm -rf target /usr/local/cargo/registry /usr/local/cargo/git

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl && rm -rf /var/lib/apt/lists/* \
    && useradd --system --create-home --shell /usr/sbin/nologin appuser
WORKDIR /app
COPY --from=rust-builder /out-bin/bulbul-safe /usr/local/bin/bulbul-safe
COPY --from=rust-builder /out-bin/drishtibook /usr/local/bin/drishtibook
COPY --from=web-builder --chown=appuser:appuser /out /app/static
COPY --chown=appuser:appuser audit-evidence.json /app/audit-evidence.json
USER appuser
ENV PORT=3000
ENV STATIC_DIR=/app/static
EXPOSE 3000
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD curl -fsS http://127.0.0.1:3000/api/health || exit 1
CMD ["/usr/local/bin/drishtibook"]
