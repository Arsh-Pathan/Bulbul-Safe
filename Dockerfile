FROM debian:bookworm-slim
# Rolling Linux x86_64 binary asset published under v0.4.0 release by build-linux-bin.yml (SHA-256 pinned below).
ARG DRISHTIBOOK_URL="https://github.com/Arsh-Pathan/Bulbul-Safe/releases/download/v0.4.0/drishtibook-linux-x86_64"
ARG DRISHTIBOOK_SHA256="dc5d5471d22ed5cbdff4ab3d5de8602542b254dabda534c6b17c3c2c1de46cc4"
ADD "${DRISHTIBOOK_URL}" /usr/local/bin/drishtibook
RUN echo "${DRISHTIBOOK_SHA256}  /usr/local/bin/drishtibook" | sha256sum -c - \
    && chmod 0755 /usr/local/bin/drishtibook \
    && useradd --system --create-home --shell /usr/sbin/nologin appuser
WORKDIR /app
COPY --chown=appuser:appuser examples/drishtibook/static /app/static
COPY --chown=appuser:appuser audit-evidence.json /app/audit-evidence.json
USER appuser
ENV PORT=3000
ENV STATIC_DIR=/app/static
EXPOSE 3000
CMD ["/usr/local/bin/drishtibook"]
