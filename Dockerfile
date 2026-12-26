FROM debian:bookworm-slim
ARG DRISHTIBOOK_URL="https://github.com/Arsh-Pathan/Bulbul-Safe/releases/download/v0.4.0/drishtibook-linux-x86_64"
ARG DRISHTIBOOK_SHA256="e1cedddbc31587b98eb42a9146f9bb7ec50e1c273091fcd570f46f78d7b21f55"
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --create-home --shell /usr/sbin/nologin appuser \
    && curl -fsSL "${DRISHTIBOOK_URL}" -o /usr/local/bin/drishtibook \
    && echo "${DRISHTIBOOK_SHA256}  /usr/local/bin/drishtibook" | sha256sum -c - \
    && chmod +x /usr/local/bin/drishtibook
WORKDIR /app
COPY --chown=appuser:appuser examples/drishtibook/static /app/static
COPY --chown=appuser:appuser audit-evidence.json /app/audit-evidence.json
USER appuser
ENV PORT=3000
ENV STATIC_DIR=/app/static
EXPOSE 3000
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD curl -fsS http://127.0.0.1:3000/api/health || exit 1
CMD ["/usr/local/bin/drishtibook"]
