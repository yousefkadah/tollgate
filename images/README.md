# Agent images

One Docker image per agent CLI that Tollgate runs headless. Use one as a project's image, and name the CLI as the run's agent.

| Folder | CLI | Agent | Size |
| --- | --- | --- | --- |
| `claude-code/` | Claude Code 2.1.353 | `claude-code` | about 0.9 GB |
| `codex/` | Codex CLI 0.179.0 | `codex` | about 1 GB |
| `gemini/` | Gemini CLI 0.74.1 | `gemini` | about 0.5 GB |

Each image is `node:24-bookworm-slim`, pinned by digest, with one CLI installed under `/opt`:

- **Pinned:** `package.json` pins the CLI's version, and `package-lock.json` pins every package by integrity hash.
- **Read-only:** the image runs as any user, on a read-only root filesystem with `HOME=/tmp`, as Tollgate's sandbox runs it. Nothing is written at run time but the CLI's own state in `/tmp`.
- **No updates or telemetry:** each image turns off the CLI's auto-updates and telemetry. The sandbox reaches nothing but the model gateway anyway.
- **Gemini's settings:** the Gemini image also sets `security.auth.selectedType` to `gemini-api-key` in its system settings. Gemini CLI 0.74 needs this to run headless against a base URL; see [DECISIONS.md](../docs/DECISIONS.md), 0027.

## Published images

Each release publishes the Codex and Gemini images to GitHub's container registry, for x86-64 and Arm:

- `ghcr.io/yousefkadah/tollgate/agent-codex`
- `ghcr.io/yousefkadah/tollgate/agent-gemini`

The release notes give each image's pinned reference. Each one is tagged with the CLI's version and the release's tag, and a project gives the digest. Before a release pushes an image, it runs the tests below on that architecture, against that image. Each published image carries a SLSA build provenance attestation, signed through Sigstore. Check one before using it:

```sh
gh attestation verify oci://ghcr.io/yousefkadah/tollgate/agent-codex@sha256:… --repo yousefkadah/tollgate
```

Releases also push a tag per architecture, such as `v0.1.0-arm64`, which the multi-architecture image is made from.

Claude Code is not published. Its license is Anthropic's own terms, not an open-source license, so Tollgate doesn't redistribute it. Build that image yourself, as below.

## Build

```sh
images/build.sh
```

This builds the three images, tags each `tollgate/agent-<folder>:<version>` and prints a pinned reference per image, such as `tollgate/agent-codex@sha256:…`. Tollgate runs images only by digest, so give the project that reference:

```sh
cargo run -- tollgate:project acme demo --repo ../my-repo \
  --image 'tollgate/agent-codex@sha256:…' --agent-arg codex
cargo run -- tollgate:run 1 --agent codex --ticket 'Fix the bug' --as engineer@example.com
```

A project's checks run in the same image, so a project that builds or tests with its own toolchain usually needs its own image `FROM` one of these, with the toolchain added.

A local build has a digest to run by only in Docker's containerd image store, the default for new Docker Desktop installs. On a server, push the image to your registry and use the digest the registry reports:

```sh
docker tag tollgate/agent-codex:0.179.0 registry.example.com/tollgate/agent-codex:0.179.0
docker push registry.example.com/tollgate/agent-codex:0.179.0
docker image inspect --format '{{index .RepoDigests 0}}' registry.example.com/tollgate/agent-codex:0.179.0
```

## Test

`tests/agent_images.rs` runs each real CLI in its image, under the sandbox, through the real model gateway, against a stub model. The stub asks for one shell command that fixes a bug and then answers. A test passes when every call the CLI made was forwarded and metered and the fix is the run's patch. CI runs these tests in the Agent images workflow. To run them locally:

```sh
images/build.sh
TOLLGATE_REQUIRE_AGENT_IMAGES=1 cargo test --test agent_images
```

Without the images the tests skip, unless `TOLLGATE_REQUIRE_AGENT_IMAGES=1` is set.

## Update a CLI

1. Change the version in the folder's `package.json`.
2. Refresh the lockfile with `npm install --package-lock-only --ignore-scripts` in that folder.
3. Update the version in the table above.
4. Rebuild the image and run the tests.

A new version that renames a flag, a setting or a tool, or changes what it sends to its model, fails the tests rather than failing runs.
