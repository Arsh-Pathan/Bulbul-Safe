FROM debian:bookworm-slim
ARG DRISHTIBOOK_URL="https://github.com/Arsh-Pathan/Bulbul-Safe/releases/download/v0.4.0/drishtibook-linux-x86_64"
ARG DRISHTIBOOK_SHA256="e6d8422b6f09e8f25358ba8f081af8de1a59b1c7eeddb62d9e94e586ea3b623e"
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
