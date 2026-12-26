# The Tollgate server, made from a release's own Linux binary. Build it from the unpacked
# release: docker build -f deploy/Dockerfile tollgate-v1.3.0-x86_64-unknown-linux-gnu
#
# It has no way to Docker, so it never runs an agent or a check itself: workers do. git seals
# and delivers, and Postgres's own programs make backups and put them back.
FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979
LABEL org.opencontainers.image.source=https://github.com/yousefkadah/tollgate \
    org.opencontainers.image.description="Tollgate, the control plane for AI coding agents" \
    org.opencontainers.image.licenses=Apache-2.0

RUN apt-get update \
    && apt-get install --yes --no-install-recommends ca-certificates curl git postgresql-client \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 10001 --user-group --no-create-home --home-dir /tmp --shell /usr/sbin/nologin tollgate

WORKDIR /app
COPY . .
# The program and its pages belong to root; only what it keeps is its own to write.
RUN chmod -R a+rX,go-w /app \
    && ln -s /app/tollgate /usr/local/bin/tollgate \
    && mkdir -p storage/app storage/logs /backups \
    && chown -R tollgate:tollgate storage /backups

USER tollgate
ENV HOME=/tmp \
    APP_ENV=production \
    APP_DEBUG=false \
    LOG_CHANNEL=stderr \
    DB_CONNECTION=postgres \
    CACHE_STORE=database \
    SESSION_DRIVER=database \
    QUEUE_CONNECTION=database \
    SERVER_HOST=0.0.0.0 \
    SERVER_PORT=8000 \
    TOLLGATE_EXECUTION=workers \
    TOLLGATE_BACKUP_DIR=/backups
VOLUME ["/app/storage", "/backups"]
EXPOSE 8000
HEALTHCHECK --interval=30s --timeout=5s --start-period=60s \
    CMD ["curl", "--fail", "--silent", "--show-error", "--output", "/dev/null", "http://127.0.0.1:8000/up"]
ENTRYPOINT ["/app/tollgate"]
CMD ["serve"]
