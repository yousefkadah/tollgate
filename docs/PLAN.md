# Tollgate build plan

Tollgate lets a chief engineer set one set of rules for every AI coding agent and code host, runs each agent in a sandbox under those rules, verifies the result independently, and delivers only the exact diff a human approved.

This plan covers **V1: governed execution**, broken into milestones that each end in something testable. V2–V4 are summarized at the end. The design is in [ARCHITECTURE.md](ARCHITECTURE.md), the threats it answers in [THREAT-MODEL.md](THREAT-MODEL.md), and the reasoning behind key choices in [DECISIONS.md](DECISIONS.md).

## How to work through this plan

- Do one milestone at a time, in order. Each one lists its acceptance tests: write them first, then make them pass.
- `crates/tollgate-core` stays free of third-party dependencies. The app at the repo root may use crates, but every trust decision (scope, hashes, approvals, journal) is made in the core.
- Never weaken a guardrail to make a test pass. If a rule seems wrong, record it in `docs/DECISIONS.md` and ask.
- Definition of done for every milestone: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` and `npm run check` all pass; docs updated.

## The run lifecycle

```mermaid
flowchart LR
    A[Admit ticket] --> B[Resolve rules]
    B --> C[Seal source]
    C --> D[Route and reserve budget]
    D --> E[Run agent in sandbox]
    E --> F[Scope check]
    F -->|violations| X[Reject with evidence]
    F --> G[Independent verification]
    G -->|fails| X
    G --> H[Build candidate hash]
    H --> I[Human approves exact hash]
    I --> J[Recompute hash and deliver draft PR]
    J --> K[Settle budget and emit evidence]
```

## V1 milestones

### M0 Repository foundation (done)

- [x] Laravel Rust app skeleton with a Cargo workspace
- [x] `crates/tollgate-core` with forbidden `unsafe` and required docs
- [x] Apache-2.0 license, NOTICE for the Laravel Rust skeleton (MIT)
- [x] CI for Rust and frontend; GitHub Pages site
- [x] Plan, architecture, threat model and decisions docs

### M1 Trust core (done)

In `crates/tollgate-core`, no dependencies:

- [x] `hash`: SHA-256 checked against NIST vectors; `FieldHasher` for unambiguous, domain-separated hashing
- [x] `glob`: repo-relative patterns (`*`, `?`, `**`), directory matching, strict path normalization
- [x] `rules`: per-level scope rules that can only tighten; built-in protected paths; fail closed with no writable rules; order-independent fingerprint
- [x] `tree`: manifests that never follow symlinks, reject special files and non-UTF-8 names; tree hash; diffs
- [x] `scope`: reports every violation (protected, not writable, symlinks, too many files)
- [x] `candidate`: approval bound to a candidate hash; typed confirmation code; agents never approve; optional strict separation of duties
- [x] `journal`: hash-chained events; any edit, removal or reorder is detected

Follow-ups:

- [ ] Evaluate replacing `hash::Sha256` with RustCrypto `sha2` behind the same API (keep the NIST tests)
- [ ] Property tests for `glob` and `scope` (for example with `proptest` as a dev-dependency only)
- [ ] Decide case-insensitive matching for repos checked out on macOS or Windows (see THREAT-MODEL.md, T8)

### M2 Sealing and sandboxed execution

Core (`std::process`, still no crates):

- [x] `seal`: write the base commit's exact tree, apply only the uncommitted paths the user selected, record the base commit and tree hash. Untracked files only when named explicitly. Reads Git objects directly rather than `git archive` (DECISIONS.md, 0006).
- [x] `sandbox`: a `Sandbox` trait plus `RunSpec` (image by digest, work tree and read-only paths, env, secrets, network, CPU, memory, PIDs, `/tmp` size, timeout)
- [x] Docker driver with hardened defaults: `--network none`, `--cap-drop ALL`, `--security-opt no-new-privileges`, read-only root with tmpfs `/tmp`, PID and memory limits, non-root user. Protected paths mounted read-only over the writable work tree (DECISIONS.md, 0007).
- [x] Local driver for development only; refuses to start unless `TOLLGATE_SANDBOX=local` and prints a warning on every run
- [x] Agent adapters that run inside the sandbox (`agent`, DECISIONS.md, 0008):
  - [x] Claude Code, Codex CLI and Gemini CLI through their headless modes: flags and JSON output checked against each CLI's current docs (and source where the docs name fields without spelling them out). The prompt goes on stdin, never on the command line; results, errors and token usage are read back.
  - [x] Any Agent Client Protocol (ACP) agent over JSON-RPC on stdio: a minimal client for one prompt turn, with a hand-written JSON reader and writer. The sandbox gained stdin: fixed input for a run, or a live conversation (`Sandbox::converse`).
- [ ] Per-run credentials: only the routed model's key enters the sandbox, from the environment or a secrets manager, never from the repo
  - [x] Core: nothing from the host environment enters a sandbox; secrets are passed explicitly, kept off command lines and redacted from debug output; an agent gets exactly one key (`agent::give_key`)
  - [ ] App: look up the routed model's key from the environment or a secrets manager

Acceptance tests (`crates/tollgate-core/tests/sandbox.rs` and `seal.rs`; Docker tests need `TOLLGATE_REQUIRE_DOCKER=1` to fail instead of skip, as CI sets):

- [x] An agent that writes to a protected file gets a permission error inside the sandbox, and the scope check still reports it if the mount is misconfigured
- [x] A run that exceeds its timeout is killed and reported, with no work tree left mounted
- [x] The sealed tree hash is identical across two seals of the same commit
- [x] An ACP agent runs a prompt turn over stdio inside the sandbox with only the routed key; one that breaks the protocol, never answers or refuses is stopped and reported (`tests/agents.rs`)
- [x] Each headless CLI gets its prompt on stdin and only its own key, and its output is read back (`tests/agents.rs`, with fake CLIs; argv and parsing as unit tests)

Follow-ups:

- [ ] Pinned agent images for Claude Code, Codex CLI and Gemini CLI, and a smoke test that runs each real CLI against a stub model endpoint once the egress proxy exists (M6). Today the flags rest on the docs and fake CLIs.
- [ ] Redact the routed key from agent output before it is stored or shown: the agent can print it (THREAT-MODEL.md, T2)
- [ ] ACP: report usage once the protocol carries billed tokens (`usage_update` gives context size only); pass the routed model when session model selection is stable

### M3 Independent verification and the candidate

- [ ] Produce the patch from manifests, not from the agent's `.git`: copy changed files onto a fresh copy of the sealed tree, then `git diff --binary` in a throwaway repo
- [ ] Verification runs in a **fresh** sandbox with no network: apply the patch to the sealed tree, then run the base branch's required checks (tests, lint, security and secret scans) configured by the org rules
- [ ] Verification report: each command, exit code, duration and the hashes of its output; the report hash feeds the candidate
- [ ] Analyze mode produces a findings report and no patch; assist mode stops after verification

Acceptance tests:

- [ ] The cheating-agent scenario from `crates/tollgate-core/tests/trust_core.rs` is rejected end to end, with real Docker
- [ ] Changing one byte of the patch after verification changes the candidate hash

### M4 Control plane (Laravel Rust app)

Read the bundled framework docs first (see AGENTS.md). Data model:

| Model | Key fields |
| --- | --- |
| Organization | name, slug |
| Membership | organization, user, role: chief_engineer, rule_approver, engineer, viewer, auditor |
| RuleSet / RuleVersion | level (org, team, repo), scope rules, allowed agents and models, data class, budgets, required checks, review routing; versions are immutable, carry a fingerprint, and need a second admin's approval to activate |
| Project | organization, code host, repo, default branch, data class |
| AgentRun | project, ticket, mode, status, rule version, agent, route, base commit, seal hash, patch hash, report, candidate hash, reserved and spent budget. Not called `Run`: that name belongs to the workflow API |
| RunEvent | run, seq, kind, payload, prev hash, hash (chained with `tollgate_core::journal`) |
| Approval | run, approver, candidate hash, created at |
| ApiToken | user or service, hashed token, scopes, last used |
| Integration | organization, provider, settings, token stored as `Encrypted<String>` |

- [ ] Run lifecycle as a durable workflow: one step per stage, blocking core calls inside `task::spawn_blocking`, the agent step with `.tries(1)` so retries never re-bill, then `run.wait_for` an approval token; the approve handler calls `workflow::resume`
- [ ] Two ways in: API tokens through a `RequestGuard` can submit runs and read status only. Rules, approvals and integrations need a browser session.
- [ ] Approval page shows the diff, verification results, cost, rule version and the confirmation code to type
- [ ] Delivery recomputes the candidate from stored artifacts and refuses on mismatch
- [ ] Rules console: edit, diff and approve rule versions; shadow mode; replay a draft rule against the last 30 days of runs
- [ ] Console commands: `tollgate:run`, `tollgate:token`, `tollgate:verify-journal`

Acceptance tests (feature tests):

- [ ] An API token cannot approve, change rules or read integration tokens
- [ ] A wrong confirmation code is rejected; a correct one resumes the workflow
- [ ] Editing a stored run event makes `tollgate:verify-journal` fail
- [ ] A rule version cannot activate without a second admin

### M5 Integrations

- [ ] GitHub App: fetch the exact revision, open draft PRs, write status checks, read CODEOWNERS and branch rules (GitHub Cloud and Enterprise Server)
- [ ] GitLab: the same for merge requests (SaaS and self-managed)
- [ ] Jira (Cloud and Data Center), GitHub Issues, GitLab Issues, Linear: import a ticket and its acceptance criteria; post the run link back
- [ ] Only trusted requesters can start runs; outside contributors' issues never trigger a run on their own; hidden text (HTML comments, zero-width characters) is shown to the human who starts the run
- [ ] SSO (OIDC or SAML) with roles mapped from identity-provider groups

### M6 Budgets, routing and closed egress

- [ ] Model routes per org: provider, model, prices, highest data class allowed, credential reference
- [ ] Routing picks the cheapest eligible route and records why others were rejected
- [ ] Budget reservation with one conditional SQL `UPDATE` so concurrent runs cannot overspend; settle from reported token usage, or charge the full reservation if usage is missing
- [ ] Egress closed by default; model traffic through a Tollgate-controlled proxy that allows only the routed provider and logs every request

### M7 Evidence, observability and rollout safety

- [ ] One signed in-toto statement per approved change: task, agent and model versions, rule fingerprint, seal hash, patch hash, verification results, approver. Follow emerging formats (JFrog Agentic Process Evidence, TODO Group AI-BOM) rather than inventing one.
- [ ] OpenTelemetry GenAI spans (`invoke_agent`, `execute_tool`) with the semantic-conventions version recorded
- [ ] Metrics from the research doc: time to merge, review load, escaped defects, gate accuracy, integrity blocks, cost per accepted change, bypasses
- [ ] Shadow mode reports and replay testing for rules

### M8 Hardening and first release

- [ ] Fuzz `glob::Pattern`, `normalize_path` and the manifest scanner
- [ ] Third-party review of the threat model; security disclosure process tested
- [ ] Signed releases with SLSA provenance; Tollgate's own PRs go through Tollgate
- [ ] Ten-minute quickstart: one binary plus SQLite runs a ticket locally and shows an agent blocked from editing a protected test
- [ ] Rule packs: payments, healthcare, infrastructure, open-source maintainers

## After V1

| Version | Scope |
| --- | --- |
| V2 Distributed execution | Coordinator plus local, private and cloud workers; gVisor, Kata and E2B sandbox drivers; Bitbucket and Azure DevOps |
| V3 Review gate | Deterministic mandatory rules plus an explainable risk score; outside AI reviewers as inputs; post-merge audits calibrate the score |
| V4 Continuous improvement | Propose missing tests, alerts and docs from production signals (Sentry, PagerDuty, Datadog), through the same gate |

## Open questions

- [ ] Self-hosted first or hosted first?
- [ ] DCO sign-off or a CLA for contributions? (DCO assumed for now.)
