# tollgate-core

The dependency-free trust core of [Tollgate](../../README.md). Everything that decides whether an AI agent's change can be trusted lives here, small enough to audit.

| Module | Purpose |
| --- | --- |
| `hash` | SHA-256 (checked against NIST vectors) and unambiguous, domain-separated field hashing |
| `glob` | Repo-relative path patterns (`*`, `?`, `**`), strict path normalization, and paths folded as macOS and Windows compare them |
| `rules` | Org, team and repo scope rules that can only tighten; built-in protected paths; rule fingerprints |
| `tree` | Manifests of a source tree that never follow symlinks; tree hashes; diffs |
| `scope` | Checks changes against the effective rules and reports every violation, including new paths that would clash on macOS or Windows |
| `candidate` | Binds an approval to the exact source, patch, checks and rules; confirmation codes |
| `journal` | Hash-chained, tamper-evident run events |
| `seal` | The exact source an agent starts from: one commit's tree from Git objects, plus only the uncommitted paths a person named |
| `sandbox` | `RunSpec` and the `Sandbox` trait; a hardened Docker driver and a development-only local driver; fixed stdin input or a live conversation over stdio |
| `agent` | Claude Code, Codex CLI and Gemini CLI in headless mode, and a minimal Agent Client Protocol client; exactly one model key per agent |
| `gateway` | Which model calls the gateway may forward: the provider's model endpoints, the run's model, and no tool that runs at the provider |
| `patch` | The exact patch, built from manifests in a throwaway repository that ignores the code's own Git settings |
| `verify` | Required checks combined across levels and rerun on the patched seal in a fresh, offline sandbox; the verification report |

```sh
cargo test -p tollgate-core
```

Sealing and patches need Git 2.40 or newer. The sandbox and verification tests use Docker and skip without it. Set `TOLLGATE_REQUIRE_DOCKER=1` to make a missing Docker fail the run, as CI does.

Rules for this crate: no third-party dependencies, no `unsafe`, every public item documented. It runs only `git`, `docker` and, inside a sandbox, the agent as external programs. The JSON it exchanges with agents goes through a small private reader and writer (`src/json.rs`).
