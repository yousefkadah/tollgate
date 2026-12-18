# @google/gemini-cli 0.74.1 for Tollgate runs. Tollgate runs it as an unprivileged user
# with a read-only root filesystem and HOME=/tmp, so the CLI lives under /opt, readable
# by anyone, and nothing it needs is written at run time. Build from this folder; the
# lockfile pins every package by integrity hash.
FROM node:24-bookworm-slim@sha256:115c0283a4266dd3efe6c0cd3841738842d8fd66fb8b4fd2eebbaee2ff7d27b8
LABEL org.opencontainers.image.source=https://github.com/yousefkadah/tollgate

WORKDIR /opt/gemini
COPY package.json package-lock.json ./
# Optional native modules (keytar, node-pty) would compile or fetch binaries at install
# time; Gemini CLI falls back to files and child processes without them.
RUN npm ci --omit=dev --omit=optional --no-audit --no-fund \
    && npm cache clean --force \
    && chmod -R a+rX /opt/gemini
# System settings override every other settings file, a repository's own included.
COPY settings.json /etc/gemini-cli/settings.json
ENV PATH=/opt/gemini/node_modules/.bin:$PATH
WORKDIR /work
USER node
CMD ["gemini", "--version"]
