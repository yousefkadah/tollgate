# @openai/codex 0.179.0 for Tollgate runs. Tollgate runs it as an unprivileged user
# with a read-only root filesystem and HOME=/tmp, so the CLI lives under /opt, readable
# by anyone, and nothing it needs is written at run time. Build from this folder; the
# lockfile pins every package by integrity hash.
FROM node:24-bookworm-slim@sha256:115c0283a4266dd3efe6c0cd3841738842d8fd66fb8b4fd2eebbaee2ff7d27b8
LABEL org.opencontainers.image.source=https://github.com/yousefkadah/tollgate

WORKDIR /opt/codex
COPY package.json package-lock.json ./
RUN npm ci --omit=dev --no-audit --no-fund \
    && npm cache clean --force \
    && chmod -R a+rX /opt/codex
ENV PATH=/opt/codex/node_modules/.bin:$PATH
WORKDIR /work
USER node
CMD ["codex", "--version"]
