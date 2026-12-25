FROM rust:1-slim-bookworm AS builder
WORKDIR /app
RUN apt-get update && apt-get install -y --no-install-recommends pkg-config ca-certificates && rm -rf /var/lib/apt/lists/*
COPY Cargo.toml ./
COPY src ./src
COPY examples/drishtibook ./examples/drishtibook
ENV CARGO_BUILD_JOBS=1
ENV CARGO_PROFILE_DEV_DEBUG=0
ENV CARGO_PROFILE_DEV_OPT_LEVEL=1
RUN cargo build --example drishtibook

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=builder /app/target/debug/examples/drishtibook /usr/local/bin/drishtibook
COPY --from=builder /app/examples/drishtibook/static /app/static
ENV PORT=3000
ENV STATIC_DIR=/app/static
EXPOSE 3000
CMD ["/usr/local/bin/drishtibook"]
