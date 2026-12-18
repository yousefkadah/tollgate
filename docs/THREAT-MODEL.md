# Threat model

Design rule: treat everything an agent reads as written by an attacker and every credential it can see as already leaked. A successful prompt injection must produce, at worst, a proposal that a human rejects, never an action.

| Id | Threat | Example | Controls | Status |
| --- | --- | --- | --- | --- |
| T1 | Injected instructions in issues, PR titles, comments or repo files | 2026 attacks made coding agents in CI read and post their own API keys; payloads hidden in HTML comments | Trusted requesters only; no auto-runs on outside users' content; hidden text shown to the human who starts a run; agent has nothing worth stealing (T2) | **Done (M5):** runs start only from members; hidden text is removed from what the agent reads, shown, and must be acknowledged; the API refuses it; a ticket changed after preview is refused |
| T2 | Secrets read from the agent's environment | Same attacks read keys from process variables | No push, deploy or long-lived tokens in the sandbox; per-run, short-lived model keys; Tollgate pushes the approved diff itself | **Core done (M2):** no host environment enters a sandbox, secrets are explicit and kept off command lines; model keys arrive with routes and short-lived keys in M6 |
| T3 | Exfiltration through allowed network paths | Keys leaked through a pre-approved domain | Egress denied by default; only the routed model provider through a logging proxy; verification sandbox has no network | **Default deny done (M2)**; proxy M6 |
| T4 | Repo config that runs code before the sandbox | A config file in a PR executed commands on the CI host | Nothing from the candidate branch runs outside the sandbox; rules come from the console and base branch; sealing runs no hooks, filters or attributes from the repo | **Done (M2, M3)**: sealing and patch building run no repo hooks, filters or attributes; checks run only in a sandbox |
| T5 | Agent games its checks | Agents edit or delete tests, or special-case test inputs | Protected paths read-only in the sandbox; scope check rejects protected changes; verification reruns base-branch tests in a fresh sandbox | **Done (M1–M3)** |
| T6 | Change slipped in after approval | One extra line added between review and merge | Approval bound to the candidate hash; delivery recomputes and refuses on mismatch | **Done (M4):** approval and delivery both rebuild the candidate from stored artifacts; a tampered patch blocks the run |
| T7 | Symlinks or special files escape the repo | A symlink to `/etc/passwd` or a host socket | Manifests never follow symlinks; any new symlink is a violation; special files rejected; seals never read through a symlinked directory; sandboxes never mount a symlink | **Done (M1, M2)** |
| T8 | Path tricks | `..` segments, absolute paths, backslashes, case-only differences on case-insensitive filesystems | Strict normalization rejects unclean paths. Case: sandboxes use case-sensitive Linux filesystems. Open: decide behavior for checkouts on macOS or Windows | Partly done (M1) |
| T9 | Audit trail tampering | Editing stored run events to hide an action | Hash-chained journal; verification on load; signed evidence statements | **Done (M4):** each run's journal is verified on every append and by `tollgate:verify-journal`; signing M7 |
| T10 | Compromised dependencies or tools | Poisoned npm package for an agent CLI; AI gateway releases that stole credentials | Trust core has no dependencies; agent images pinned by digest; lockfiles and hash checks; no central store of every model key | Ongoing |
| T11 | Self-approval and privilege mix-ups | An agent or its token approves its own change | Agents never approve; API tokens can't approve or change rules; optional strict separation between requester and approver | **Done (M4):** tokens can only submit and read runs; browser routes refuse any `Authorization` header; requester approval is off unless rules allow it |
| T12 | Rule weakening | A team or repo loosens org rules | Lower levels can only tighten; rule versions need a second admin and are fingerprinted into every run | **Done (M4):** the policy and a database constraint both require a second admin; a version whose document no longer matches its fingerprint is refused |
| T13 | Bypassing Tollgate entirely | Direct pushes, admin overrides, other deploy paths | Out of Tollgate's direct control: report bypasses and keep code-host branch protection as the final gate | Planned M7 |
| T14 | The delivered change differs from the approved one | A compromised proxy, integration or host API stores other bytes, or adds a file | Write files through the API and check every blob ID and the commit's full file list against the approved change before the branch exists; never merge | **Done (M5):** GitHub stops before creating the branch; GitLab deletes a commit that fails |
| T15 | Code-host credentials leak while fetching | Tokens in process arguments or URLs, credential helpers, protocol downgrades, error bodies echoed into logs | Token passed to Git through environment configuration; no helpers, hooks or global config; HTTPS only by default; errors carry status codes only | **Done (M5)** |
| T16 | Identity provider over-reach | An identity provider marks someone else's address as verified to sign in to their account | Link by email only to verified addresses on accounts in no other organization; roles recomputed from groups at every sign-in | **Done (M5)** |

Map controls to the OWASP Top 10 for Agentic Applications when reviewing coverage.

## Reporting a vulnerability

See [SECURITY.md](../SECURITY.md).
