#!/bin/sh
# Builds Tollgate's agent images, each tagged tollgate/agent-<folder>:<CLI version>, and
# prints each one's pinned reference for a project's image field. Without BuildKit's own
# provenance record each image is a single manifest, which a registry takes in one write;
# a release attests the images it publishes instead.
# Usage: images/build.sh [claude-code] [codex] [gemini]
set -eu
cd "$(dirname "$0")"
[ $# -gt 0 ] || set -- claude-code codex gemini
for folder in "$@"; do
    version=$(sed -n 's/^ *"@[^"]*": "\([^"]*\)".*$/\1/p' "$folder/package.json")
    [ -n "$version" ] || { echo "no CLI version in $folder/package.json" >&2; exit 1; }
    docker build --quiet --provenance=false --tag "tollgate/agent-$folder:$version" "$folder" >/dev/null
    echo "tollgate/agent-$folder@$(docker image inspect --format '{{.Id}}' "tollgate/agent-$folder:$version")"
done
