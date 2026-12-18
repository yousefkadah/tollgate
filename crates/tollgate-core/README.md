# tollgate-core

The dependency-free trust core of [Tollgate](../../README.md). Everything that decides whether an AI agent's change can be trusted lives here, small enough to audit.

| Module | Purpose |
| --- | --- |
| `hash` | SHA-256 (checked against NIST vectors) and unambiguous, domain-separated field hashing |
| `glob` | Repo-relative path patterns (`*`, `?`, `**`) and strict path normalization |
| `rules` | Org, team and repo scope rules that can only tighten; built-in protected paths; rule fingerprints |
| `tree` | Manifests of a source tree that never follow symlinks; tree hashes; diffs |
| `scope` | Checks changes against the effective rules and reports every violation |
| `candidate` | Binds an approval to the exact source, patch, checks and rules; confirmation codes |
| `journal` | Hash-chained, tamper-evident run events |

```sh
cargo test -p tollgate-core
```

Rules for this crate: no third-party dependencies, no `unsafe`, every public item documented.
