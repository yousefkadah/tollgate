# @anthropic-ai/claude-code 2.1.353 for Tollgate runs. Tollgate runs it as an unprivileged user
# with a read-only root filesystem and HOME=/tmp, so the CLI lives under /opt, readable
# by anyone, and nothing it needs is written at run time. Build from this folder; the
# lockfile pins every package by integrity hash.
FROM node:24-bookworm-slim@sha256:115c0283a4266dd3efe6c0cd3841738842d8fd66fb8b4fd2eebbaee2ff7d27b8

WORKDIR /opt/claude-code
COPY package.json package-lock.json ./
# npm installs the musl build too; the Debian base runs the glibc one the launcher links.
RUN npm ci --omit=dev --no-audit --no-fund \
    && rm -rf node_modules/@anthropic-ai/claude-code-linux-*-musl \
    && npm cache clean --force \
    && chmod -R a+rX /opt/claude-code
# Claude Code's own updater and the traffic Tollgate turns off per run anyway.
ENV DISABLE_AUTOUPDATER=1
ENV PATH=/opt/claude-code/node_modules/.bin:$PATH
WORKDIR /work
USER node
CMD ["claude", "--version"]
