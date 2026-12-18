# Threat model

Design rule: treat everything an agent reads as written by an attacker and every credential it can see as already leaked. A successful prompt injection must produce, at worst, a proposal that a human rejects, never an action.

| Id | Threat | Example | Controls | Status |
| --- | --- | --- | --- | --- |
| T1 | Injected instructions in issues, PR titles, comments or repo files | 2026 attacks made coding agents in CI read and post their own API keys; payloads hidden in HTML comments | Trusted requesters only; no auto-runs on outside users' content; hidden text shown to the human who starts a run; agent has nothing worth stealing (T2); task text reaches the agent only on stdin, never on its command line, so it can't pass the CLI a flag | **Command line done (M2)**; requesters and hidden text M5 |
| T2 | Secrets read from the agent's environment | Same attacks read keys from process variables | No push, deploy or long-lived tokens in the sandbox; per-run, short-lived model keys; Tollgate pushes the approved diff itself | **Core done (M2):** no host environment enters a sandbox, secrets are explicit and kept off command lines, an agent gets exactly one key; key lookup M4, short-lived keys M6. Open: the agent can print its key, so redact it from stored output |
| T3 | Exfiltration through allowed network paths | Keys leaked through a pre-approved domain | Egress denied by default; only the routed model provider through a logging proxy; verification sandbox has no network | **Default deny done (M2)**; proxy M6 |
| T4 | Repo config that runs code before the sandbox | A config file in a PR executed commands on the CI host | Nothing from the candidate branch runs outside the sandbox; rules come from the console and base branch; sealing runs no hooks, filters or attributes from the repo | **Seal done (M2)**; verification M3 |
| T5 | Agent games its checks | Agents edit or delete tests, or special-case test inputs | Protected paths read-only in the sandbox; scope check rejects protected changes; verification reruns base-branch tests in a fresh sandbox | **Core and sandbox done (M1, M2)**; verification M3 |
| T6 | Change slipped in after approval | One extra line added between review and merge | Approval bound to the candidate hash; delivery recomputes and refuses on mismatch | **Core done (M1)**; delivery M4 |
| T7 | Symlinks or special files escape the repo | A symlink to `/etc/passwd` or a host socket | Manifests never follow symlinks; any new symlink is a violation; special files rejected; seals never read through a symlinked directory; sandboxes never mount a symlink | **Done (M1, M2)** |
| T8 | Path tricks | `..` segments, absolute paths, backslashes, case-only differences on case-insensitive filesystems | Strict normalization rejects unclean paths. Case: sandboxes use case-sensitive Linux filesystems. Open: decide behavior for checkouts on macOS or Windows | Partly done (M1) |
| T9 | Audit trail tampering | Editing stored run events to hide an action | Hash-chained journal; verification on load; signed evidence statements | **Core done (M1)**; storage M4; signing M7 |
| T10 | Compromised dependencies or tools | Poisoned npm package for an agent CLI; AI gateway releases that stole credentials | Trust core has no dependencies; agent images pinned by digest; lockfiles and hash checks; no central store of every model key | Ongoing |
| T11 | Self-approval and privilege mix-ups | An agent or its token approves its own change | Agents never approve; API tokens can't approve or change rules; optional strict separation between requester and approver | **Core done (M1)**; app M4 |
| T12 | Rule weakening | A team or repo loosens org rules | Lower levels can only tighten; rule versions need a second admin and are fingerprinted into every run | **Core done (M1)**; console M4 |
| T13 | Bypassing Tollgate entirely | Direct pushes, admin overrides, other deploy paths | Out of Tollgate's direct control: report bypasses and keep code-host branch protection as the final gate | Planned M7 |
| T14 | Agent reaches the host through its client protocol | An ACP agent asks the client to read `~/.ssh` or run a terminal command, which would happen outside the sandbox | The ACP client offers no file system, terminal or MCP servers and answers those requests "method not found"; it reads agent messages strictly, with limits on line length and nesting | **Done (M2)** |

Map controls to the OWASP Top 10 for Agentic Applications when reviewing coverage.

## Reporting a vulnerability

See [SECURITY.md](../SECURITY.md).
