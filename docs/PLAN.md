# Tollgate build plan

Tollgate lets a chief engineer set one set of rules for every AI coding agent and code host, runs each agent in a sandbox under those rules, verifies the result independently, and delivers only the exact diff a human approved.

This plan covers **V1: governed execution**, broken into milestones that each end in something testable. V2–V6 are summarized at the end. The design is in [ARCHITECTURE.md](ARCHITECTURE.md), the threats it answers in [THREAT-MODEL.md](THREAT-MODEL.md), and the reasoning behind key choices in [DECISIONS.md](DECISIONS.md).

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

- [x] Evaluate replacing `hash::Sha256` with RustCrypto `sha2` behind the same API: kept our own (DECISIONS.md, 0024)
- [x] Property tests for `glob` and `scope`, with the core's seeded generator rather than `proptest` (0024)
- [x] Decide case-insensitive matching for repos checked out on macOS or Windows: protected paths match any case, and same-name paths are a violation (THREAT-MODEL.md, T8; DECISIONS.md, 0023)

### M2 Sealing and sandboxed execution (done)

Core (`std::process`, still no crates):

- [x] `seal`: write the base commit's exact tree, apply only the uncommitted paths the user selected, record the base commit and tree hash. Untracked files only when named explicitly. Reads Git objects directly rather than `git archive` (DECISIONS.md, 0006).
- [x] `sandbox`: a `Sandbox` trait plus `RunSpec` (image by digest, work tree and read-only paths, env, secrets, network, CPU, memory, PIDs, `/tmp` size, timeout)
- [x] Docker driver with hardened defaults: `--network none`, `--cap-drop ALL`, `--security-opt no-new-privileges`, read-only root with tmpfs `/tmp`, PID and memory limits, non-root user. Protected paths mounted read-only over the writable work tree (DECISIONS.md, 0007).
- [x] Local driver for development only; refuses to start unless `TOLLGATE_SANDBOX=local` and prints a warning on every run
- [x] Agent adapters that run inside the sandbox (`agent`, DECISIONS.md, 0021):
  - [x] Claude Code, Codex CLI and Gemini CLI through their headless modes: flags and JSON output checked against each CLI's current docs (and source where the docs name fields without spelling them out). The prompt goes on stdin, never on the command line; results, errors and token usage are read back.
  - [x] Any Agent Client Protocol (ACP) agent over JSON-RPC on stdio: a minimal client for one prompt turn, with a hand-written JSON reader and writer. The sandbox gained stdin: fixed input for a run, or a live conversation (`Sandbox::converse`).
- [x] Per-run credentials: only the routed model's key enters the sandbox, from the environment or a secrets manager, never from the repo
  - [x] Core: nothing from the host environment enters a sandbox; secrets are passed explicitly, kept off command lines and redacted from debug output; an agent gets exactly one key (`agent::give_key`)
  - [x] App: the gateway reads the route's key from the environment (`env:NAME`, M6), so no provider key enters a sandbox at all; the agent holds the run's gateway token instead, in the one variable its CLI reads. Secrets managers aren't wired in: a credential reference is `env:` only.
- [x] The app runs the adapters (DECISIONS.md, 0022): a run names `command`, `claude-code`, `codex` or `acp`. A CLI gets the ticket on stdin, a route to its own vendor's models, and the gateway through its documented base-URL setting. Gemini CLI waits for the gateway to serve Google's API.

Acceptance tests (`crates/tollgate-core/tests/sandbox.rs` and `seal.rs`; Docker tests need `TOLLGATE_REQUIRE_DOCKER=1` to fail instead of skip, as CI sets):

- [x] An agent that writes to a protected file gets a permission error inside the sandbox, and the scope check still reports it if the mount is misconfigured
- [x] A run that exceeds its timeout is killed and reported, with no work tree left mounted
- [x] The sealed tree hash is identical across two seals of the same commit
- [x] An ACP agent runs a prompt turn over stdio inside the sandbox with only the routed key; one that breaks the protocol, never answers or refuses is stopped and reported (`tests/agents.rs`)
- [x] Each headless CLI gets its prompt on stdin and only its own key, and its output is read back (`tests/agents.rs`, with fake CLIs; argv and parsing as unit tests)
- [x] In the app, Claude Code, Codex and Gemini CLI runs get the ticket on stdin, hold only the run's gateway token and reach their model through the gateway; an ACP agent's answer is an analyze run's findings; a CLI's error fails the run with its reason; an agent Tollgate can't run, or a CLI with no route to its vendor, is refused before anything is reserved (app `tests/agents.rs`)

Follow-ups:

- [x] Pinned agent images for Claude Code, Codex CLI and Gemini CLI (`images/`), and a smoke test that runs each real CLI against a stub model endpoint through the real gateway (`tests/agent_images.rs`, in CI's Agent images workflow). The real CLIs turned up three fixes: Codex's own model provider, OpenAI namespace tools, and Gemini's auth type (DECISIONS.md, 0027)
- [x] Gemini CLI in the app: the gateway serves Google's Gemini API (model in the path, `x-goog-api-key`, `usageMetadata`), and current Gemini CLI accepts a plain-HTTP base URL (DECISIONS.md, 0026)
- [x] Redact the routed key from agent output before it is stored or shown: the agent can print it (THREAT-MODEL.md, T2). The app keeps only hashes of an agent's output, plus its answer and its error, with the run's token removed from both
- [x] ACP: ask the agent for the routed model through its model selector, a session config option, stable since schema 1.39 (DECISIONS.md, 0028)
- [ ] ACP: report usage once stable ACP carries billed tokens. Schema 1.39 has token counts only as the unstable `cumulativeUsage`; stable `usage_update` gives context size and an optional cost. The gateway meters every call meanwhile

### M3 Independent verification and the candidate (done)

- [x] Produce the patch from manifests, not from the agent's `.git`: copy changed files onto a fresh copy of the sealed tree, then `git diff --binary` in a throwaway repo (`patch`; DECISIONS.md, 0008)
- [x] Verification runs in a **fresh** sandbox with no network: apply the patch to the sealed tree, then run the base branch's required checks (tests, lint, security and secret scans) configured by the org rules (`verify::run`, `verify::Checks`)
- [x] Verification report: each command, exit code, duration and the hashes of its output; the report hash feeds the candidate (`verify::Report`, `Candidate::assemble`)
- [x] Analyze mode produces a findings report and no patch; assist mode stops after verification (`Mode::verifies`, `Mode::delivers`, read-only analyze runs, `verify::Findings`; the run workflow in M4 follows them)

Acceptance tests (`crates/tollgate-core/tests/verification.rs`):

- [x] The cheating-agent scenario from `crates/tollgate-core/tests/trust_core.rs` is rejected end to end, with real Docker
- [x] Changing one byte of the patch after verification changes the candidate hash

### M4 Control plane (Laravel Rust app) (done)

Read the bundled framework docs first (see AGENTS.md). Data model:

| Model | Key fields |
| --- | --- |
| Organization | name, slug |
| Membership | organization, user, role: chief_engineer, rule_approver, engineer, viewer, auditor |
| RuleSet / RuleVersion | level (org, team, repo), scope rules, allowed agents and models, data class, budgets, required checks, review routing; versions are immutable, carry a fingerprint, and need a second admin's approval to activate (or their proposer's, alone in the organization, marked as such) |
| Project | organization, code host, repo, default branch, data class |
| AgentRun | project, ticket, mode, status, rule version, agent, route, base commit, seal hash, patch hash, report, candidate hash, reserved and spent budget. Not called `Run`: that name belongs to the workflow API |
| RunEvent | run, seq, kind, payload, prev hash, hash (chained with `tollgate_core::journal`) |
| Approval | run, approver, candidate hash, created at |
| ApiToken | user or service, hashed token, scopes, last used |
| Integration | organization, provider, settings, token stored as `Encrypted<String>` |

- [x] Run lifecycle as a durable workflow: one step per stage, blocking core calls inside `task::spawn_blocking`, the agent step with `.tries(1)` so retries never re-bill, then `run.wait_for` an approval token; the approve handler calls `workflow::resume` (`RunAgent` in `src/workflows`, stages in `src/actions/runs.rs`; the approval token names the candidate, so it can only resume the run waiting for that exact change)
- [x] Two ways in: API tokens through a `RequestGuard` can submit runs and read status only. Rules, approvals and integrations need a browser session. (Tokens carry `runs:submit` and `runs:read` scopes; every browser route refuses any request with an `Authorization` header.)
- [x] Approval page shows the diff, verification results, cost, rule version and the confirmation code to type
- [x] Delivery recomputes the candidate from stored artifacts and refuses on mismatch (the run is marked blocked). Until M5, delivery writes the exact patch, applied to a fresh copy of the seal, to the work directory; only local repositories can be run.
- [x] Rules console: edit, diff and approve rule versions; shadow mode; replay a draft rule against the last 30 days of runs. Review routing waits for M5, which reads CODEOWNERS and branch rules.
- [x] Console commands: `tollgate:run`, `tollgate:token`, `tollgate:verify-journal`, plus `tollgate:project` to add a local repository

Acceptance tests (feature tests):

- [x] An API token cannot approve, change rules or read integration tokens (`tests/api_tokens.rs`)
- [x] A wrong confirmation code is rejected; a correct one resumes the workflow (`tests/approvals.rs`, which also tampers with a patch after approval and checks delivery refuses it)
- [x] Editing a stored run event makes `tollgate:verify-journal` fail (`tests/journal.rs`)
- [x] A rule version cannot activate without a second admin (`tests/rules.rs`; a database check constraint backs the policy). V8 lets someone alone in their organization approve their own, marked as such
- [x] End to end in Docker: an honest run is verified, approved and delivered; a cheating agent can't touch the protected test and fails verification; writes outside the writable paths are rejected; analyze runs change nothing (`tests/runs.rs`)

### M5 Integrations (done)

- [x] GitHub, through a GitHub App or a token: fetch the exact revision, open draft PRs, write status checks, read CODEOWNERS and branch rules (GitHub Cloud and Enterprise Server, through the integration's `url` and `api_url`). Delivery writes the approved files through the API as one commit and checks the host's comparison and every blob ID against the approved change before it creates the branch (`src/integrations/code_host.rs`).
- [x] GitLab: the same for merge requests (SaaS and self-managed). GitLab creates the branch with the commit, so a commit that fails the check is deleted.
- [x] Jira (Cloud with an email and API token, Data Center with a personal access token), GitHub Issues, GitLab Issues, Linear: import a ticket and its acceptance criteria; post the run link back when the run starts and when it is delivered (`src/integrations/tickets.rs`)
- [x] Only trusted requesters can start runs; outside contributors' issues never trigger a run on their own; hidden text (HTML comments, zero-width characters) is shown to the human who starts the run. Runs start only from the console or an API token belonging to someone who may start runs; nothing starts a run from a webhook. Hidden text is removed before the agent reads the ticket (`tollgate_core::ticket`), the person starting the run must confirm they read it, and the API refuses tickets that contain any.
- [x] SSO with roles mapped from identity-provider groups: OpenID Connect, with the role recomputed at every sign-in. SAML is not built; most identity providers that speak SAML also speak OpenID Connect.

Acceptance tests (feature tests, against faked code-host and tracker APIs):

- [x] A GitHub run seals the commit the host names, shows code owners and branch rules, and delivers a draft PR built from exactly the approved bytes; GitHub App sign-in uses a short-lived installation token (`tests/code_hosts.rs`)
- [x] Delivery stops before any branch exists if the host stores other bytes or reports a file no one approved; GitLab removes a commit that fails the check (`tests/code_hosts.rs`)
- [x] By default Git fetches over HTTPS only (`tests/code_hosts.rs`)
- [x] Hidden ticket text is shown, removed from what the agent reads, and must be acknowledged; a ticket edited after preview is refused; the API refuses hidden text (`tests/tickets.rs`)
- [x] Groups decide roles at every sign-in; an identity provider can't take over an account in another organization (`tests/single_sign_on.rs`)

Still open, needing outside parties: a check against live GitHub, GitLab, Jira and Linear accounts, and a GitHub App registration for the project.

### M6 Budgets, routing and closed egress (done)

- [x] Model routes per org: provider, model, prices, highest data class allowed, credential reference (`env:NAME`; keys are never stored)
- [x] Routing picks the cheapest eligible route and records why others were rejected
- [x] Budget reservation with one conditional SQL `UPDATE` so concurrent runs cannot overspend; settle from reported token usage, or charge the full reservation if usage is missing
- [x] Egress closed by default; model traffic through a Tollgate-controlled proxy that allows only the routed provider and logs every request
- [x] The gateway forwards only tools the agent runs itself: provider-side web search, URL fetching, code execution and remote MCP servers are refused, by an allow-list in the trust core (`gateway`; DECISIONS.md, 0025)

Acceptance tests:

- [x] The cheapest route the rules allow is chosen, and each other route records why it was passed over (`tests/model_routes.rs`, `routing` unit tests in the core)
- [x] A run no route or budget allows, or on code more sensitive than the rules allow, is refused before it starts (`tests/model_routes.rs`)
- [x] Concurrent reservations never pass the monthly limit, and the database refuses a negative hold (`tests/model_routes.rs`)
- [x] Settlement charges what the gateway metered, or the whole hold when any usage is unknown, once (`tests/model_routes.rs`)
- [x] The gateway forwards only the run's model and endpoints, with the route's key and never the run's token, and stops at the hold; streamed usage is metered (`tests/model_routes.rs`)
- [x] A call declaring a tool that runs at the provider is refused and logged, never forwarded; a Google call reaches the run's model with the real key and is metered (`tests/model_routes.rs`, `gateway` unit tests in the core)
- [x] A Docker agent reaches its model only through the gateway, and nothing else (`tests/model_routes.rs`, `crates/tollgate-core/tests/sandbox.rs`)

Still open, needing outside parties: a run against live Anthropic, OpenAI and Google accounts. Providers don't issue per-run keys, so the run's gateway token stands in for one.

### M7 Evidence, observability and rollout safety (done)

- [x] One signed in-toto statement per approved change: task, agent and model versions, rule fingerprint, seal hash, patch hash, verification results, approver. An in-toto v1 statement in a DSSE envelope, which JFrog Evidence and other in-toto tools accept; no published agent predicate fit, so the predicate is documented in [EVIDENCE.md](EVIDENCE.md).
- [x] OpenTelemetry GenAI spans (`invoke_agent`, `execute_tool`, and `chat` for each model call) with the semantic-conventions version recorded on every span
- [x] Metrics from the research doc: review load, integrity blocks, cost per accepted change, time to delivery and review wait. Escaped defects, gate accuracy and bypasses need incident data or a view of the code host Tollgate doesn't have; the page names them instead of guessing.
- [x] Time to merge from the code host: a scheduled check asks GitHub or GitLab what became of each delivered request. It times delivery to merge, and flags a merge whose head isn't the delivered commit (DECISIONS.md, 0031)
- [x] Shadow mode reports and replay testing for rules (replay since M4)

Acceptance tests:

- [x] A delivered change gets a signed statement that says what happened; a statement edited after signing, signed by another key, or no longer matching its run fails the check; without a key it is issued unsigned and says so (`tests/evidence.rs`, `evidence` unit tests in the core)
- [x] An agent run and each check are traced as GenAI spans, failures with `error.type`; each model call through the gateway is a `chat` span with its usage (`tests/telemetry.rs`)
- [x] Metrics count what the gate did, only for roles allowed to see them; a shadow rule version reports what it would have stopped (`tests/metrics.rs`)
- [x] Merges are timed and checked (`tests/merges.rs`):
  - a merged request is timed from delivery to merge, a closed one is counted, and an open one is asked about again later;
  - a request merged with commits no one approved is flagged and counted;
  - a host that fails leaves its runs to the next check.

Still open, needing outside parties: a check that JFrog Evidence ingests a statement, and the metrics that need incident data.

### M8 Hardening and first release

- [x] Fuzz `glob::Pattern`, `normalize_path` and the manifest scanner: coverage-guided libFuzzer targets, nightly in CI, and a dependency-free randomized test in the core's own suite
- [ ] Third-party review of the threat model; security disclosure process tested. Needs outside parties: a reviewer, and a test report through GitHub's private vulnerability reporting, which must be switched on first. The disclosure process is written down in `SECURITY.md`.
- [x] Signed releases with SLSA provenance: [v0.1.0](https://github.com/yousefkadah/tollgate/releases/tag/v0.1.0). Its binaries, its checksums and the Codex and Gemini images carry build provenance signed through Sigstore. The images were tested on both architectures before they were pushed (DECISIONS.md, 0029).
- [ ] Tollgate's own PRs go through Tollgate. Needs a hosted deployment with the GitHub App installed.
- [x] Ten-minute quickstart: one binary plus SQLite runs a ticket locally and shows an agent blocked from editing a protected test
- [x] Rule packs: payments, healthcare, infrastructure, open-source maintainers

Acceptance tests:

- [x] Thousands of generated hostile paths, patterns and file trees never break the invariants, and the test catches a normalizer that lets `..` through and a scanner that follows symlinks (`crates/tollgate-core/tests/random_inputs.rs`). The three fuzz targets ran a minute each locally without a finding.
- [x] The quickstart stops an agent that edits the protected test, leaves the fix waiting for approval, can run again, and refuses production (`tests/quickstart.rs`). It also ran by hand from a release-shaped folder on SQLite.
- [x] The whole application suite passes on SQLite as well as Postgres (CI)
- [x] Each rule pack only adds restrictions, and only once a second admin approves it; only people who propose rules can add one, once (`tests/rule_packs.rs`)

## After V1

| Version | Scope |
| --- | --- |
| V2 Distributed execution | Coordinator plus local, private and cloud workers; gVisor, Kata and E2B sandbox drivers; Bitbucket and Azure DevOps |
| V3 Review gate | Deterministic mandatory rules plus an explainable risk score; outside AI reviewers as inputs; post-merge audits calibrate the score |
| V4 Continuous improvement | Propose missing tests, alerts and docs from production signals (Sentry, PagerDuty, Datadog), through the same gate |
| V5 Review loop | Decline a change or send it back to the agent with notes; tell people when they're needed; services for checks; agent scorecards |
| V6 Rules as code and compliance (done) | Rules from a policy repository, still approved in the console; the journal and evidence exported to a SIEM or object storage, with retention; challenger routes compared on the scorecards |

### V2 Distributed execution (built; Kata and the real E2B still to test)

- [x] gVisor and Kata Containers as runtimes of the Docker driver (`TOLLGATE_SANDBOX=gvisor` or `kata`). Rules name the sandboxes they accept, and a run stops wherever the sandbox in use isn't one of them (DECISIONS.md, 0032)
- [x] E2B sandbox driver (`TOLLGATE_SANDBOX=e2b`), for agents and checks in E2B's hosted microVMs, accepted only by rules that name `e2b` (DECISIONS.md, 0037)
- [x] Coordinator plus local, private and cloud workers, self-hosted first. Workers registered from the console pull the agent and the checks as jobs; the control plane rebuilds and scope-checks the changes on its own seal and accepts only reports that answer the run's required checks (DECISIONS.md, 0035 and 0036)
- [x] Azure DevOps delivery as draft pull requests, with branch policies read for the reviewer and merges timed (DECISIONS.md, 0033)
- [x] Bitbucket Cloud delivery as draft pull requests, with modes checked, branch restrictions read for the reviewer and merges timed (DECISIONS.md, 0034)

Acceptance tests:

- [x] A runtime Docker doesn't have never falls back to runc (`crates/tollgate-core/tests/sandbox.rs`)
- [x] Rules that need a sandbox this deployment lacks refuse the run. A worker with the wrong sandbox runs neither the agent nor the checks, and a change verified elsewhere can't be approved (`tests/sandboxes.rs`)
- [x] Under gVisor, every core sandbox, verification and agent test passes, and the agent sees gVisor's kernel. `TOLLGATE_TEST_RUNTIME=gvisor` moves every core Docker test onto gVisor; all 157 passed on Linux in a Docker daemon with gVisor installed. The run found that Docker's DNS doesn't reach gVisor, so the agent now finds the gateway through its hosts file.
- [ ] The same under Kata Containers. Needs a Linux host with hardware virtualization.
- [x] An agent in E2B runs as an unprivileged user with the ticket on its input, and everything it changes comes back. It can't write, delete or move a read-only path or the directories above one, and a template whose agent can become root is refused. A command past its time is stopped. A returned tree with a special file, a path out of the tree or more than the limit is refused and leaves the work tree as it was, and the sandbox is killed however the run ends. Checks don't send their tree back. The sandbox may reach nothing, or only the gateway's addresses. Code goes to E2B only where the rules name it (`crates/tollgate-core/tests/e2b.rs` against a scripted E2B, `tests/e2b.rs` against a Docker-backed stand-in; tar archives in `crates/tollgate-core/tests/tar.rs`, randomized in `random_inputs.rs` and fuzzed)
- [ ] The same against the real E2B. Needs an E2B account: `tests/e2b.rs` runs it when `TOLLGATE_TEST_E2B_TEMPLATE` and `TOLLGATE_E2B_API_KEY` are set.
- [x] An Azure DevOps run starts from the host's commit and delivers exactly the approved bytes as a draft pull request. A pushed commit whose bytes, files or parent differ is deleted again, and no pull request opens. A change to an executable file is refused before anything is sent. A completed pull request is timed to its merge and an abandoned one counts as closed (`tests/azure_devops.rs`, against a faked API)
- [x] A bundle carries any change, symlinks and file modes included, back to the same tree. A bundle cut short, run long or naming a path twice or out of order is refused, and one that would write through a symlink, delete what isn't there or give another tree than it promises leaves nothing behind (`crates/tollgate-core/tests/bundle.rs`, and randomized in `random_inputs.rs`)
- [x] A private worker runs the agent and a cloud worker the checks, each in Docker, and the run waits for approval with the exact change. The worker that ran the agent is never given its checks. Changes to protected paths are rejected and changes that don't give their promised tree are refused, on the control plane. A passing report for other checks, or from another sandbox, stops the run. A worker takes no job from another organization, above its data class or in a sandbox the rules refuse; worker and API tokens open only their own routes. A job nobody finishes stops its run and closes its gateway (`tests/workers.rs`)
- [x] A Bitbucket run delivers exactly the approved bytes as a draft pull request. A commit whose bytes, files, parent or file modes differ is deleted again, and no pull request opens. A path the upload can't name exactly is refused before anything is sent. A merged pull request is timed to its merge with its full head commit, and a declined or superseded one counts as closed (`tests/bitbucket.rs`, against a faked API)

### V3 Review gate (done)

- [x] Mandatory review rules and an explainable risk score. Rules say how many people must approve every change, more for changes to named paths or one with a given role, and which paths are sensitive. The trust core scores each verified change from what it touches, every point with its reason, and a score at or past the rules' threshold adds their high-risk requirement. A change is delivered only once distinct people meet every requirement, counted again at delivery (DECISIONS.md, 0038)
- [x] Outside AI reviewers as inputs: a reviewer reads the verified change in a sandbox, and its findings can raise the score or add a requirement, never approve or lower anything. A reviewer that fails or answers out of format counts as one that found a problem, and the candidate binds every verdict (DECISIONS.md, 0039)
- [x] Post-merge audits calibrate the score: what became of delivered changes (kept, reverted, or fixed again soon after) in each risk band, as a report the chief engineer acts on through a rule change. Two weeks after a merge, the trust core reads the approved patch against the merged branch, file by file, and the metrics page sets the results against each change's risk band and factors (DECISIONS.md, 0040)

Acceptance tests:

- [x] Every point of a change's score comes from a factor with its reason and the paths behind it, and the same change always gets the same score. Every level's requirements apply, so a level can add requirements but not loosen another's. Approvals count once per person, and a role requirement counts only people with that role. A change list that isn't exactly the verified change is refused (`crates/tollgate-core/tests/review.rs`)
- [x] A run whose rules need two approvals waits after the first and is delivered after the second, and nobody approves twice. A change to a path that needs a chief engineer waits for one. A high-risk change needs the rules' extra approvals and a small one doesn't. Delivery counts the approvals again and blocks a run whose approvals no longer meet the rules. The run page shows the score, its reasons and what is still needed, and the evidence lists every approver (`tests/reviews.rs`)
- [x] A reviewer's findings only ever add points and requirements, and a reviewer that gives no verdict, for any reason, adds as a finding would. Its answer is read strictly: one findings object, nothing else in it. A verdict for another tree or another reviewer is refused (`crates/tollgate-core/tests/review.rs`, `random_inputs.rs`)
- [x] A reviewer runs in Docker on the patched tree with the ticket and the patch, and its high finding makes the change wait for a chief engineer; nothing it writes is kept. A reviewer that fails or answers out of format brings on its requirement. An answer changed after it was read can't be approved or delivered. A reviewer's gateway token works only while it runs, on its own budget. With workers the reviewers never run where the agent ran. The run page and the evidence show every finding (`tests/reviewers.rs`, `tests/workers.rs`)
- [x] An approved change is kept while its files are as it left them, whatever else changes around it, reverted once every file is back as before, and reworked when any file was changed again or only some were undone. The audit reads one commit, never a work tree, and refuses anything that isn't a full commit ID or a patch (`crates/tollgate-core/tests/audit.rs`)
- [x] A change merged two weeks ago is audited once on the branch it merged into, and a newer, older, closed or unreadable one is not; the journal records each audit with the commit it read. The metrics page shows the outcomes in each risk band and with each factor, lists the changes not kept, and says when low-risk changes fare no better than high-risk ones (`tests/audits.rs`)

### V4 Continuous improvement (done)

- [x] Production signals propose improvements, Sentry first. Tollgate reads the errors each project's Sentry project resolved and proposes a regression test for each. Rules opt in by naming where a test proposal may write, which only narrows a run's scope. A person reads exactly what the agent will read and starts the run, which goes through the same gate (DECISIONS.md, 0041)
- [x] Incidents and monitors: PagerDuty incidents and Datadog monitors propose alerts and runbook docs, under the paths the rules give each kind. An incident a person opened proposes an alert; one an integration opened, or a monitor that fired and recovered, proposes a runbook (DECISIONS.md, 0043)
- [x] Whether it helped: what became of each signal after its improvement merged, such as an error that came back, on the metrics page (DECISIONS.md, 0044)

Acceptance tests:

- [x] A test proposal can change only paths every level gives tests, whatever the rules' writable paths allow, and protected paths stay protected. The agent reads only the error, where it happened, how often, and the application's own frames, each on one capped line, with hidden text removed and reported (`crates/tollgate-core/tests/improvement.rs`)
- [x] An incident a person opened proposes an alert, and one an integration raised, or a monitor that fired and recovered, proposes a runbook. Each reads only the incident's title, service, urgency and times, or the monitor's name, type, query and time, on capped lines with hidden text removed, and may change only the paths every level gives its kind (`crates/tollgate-core/tests/improvement.rs`)
- [x] Resolved PagerDuty incidents and recovered Datadog monitors become alert and runbook proposals once, only where the rules give that kind paths, and never read incident descriptions, alert details, assignees or monitor messages. A started alert or runbook proposal may change only its kind's paths (`tests/improvements.rs`)
- [x] Two weeks after a proposal's change merges, Tollgate asks its source once whether the signal came back: the error seen again, another incident a person reported on the service, the same incident or monitor firing again. It records how long a recurring incident took to resolve against the original, journals the outcome on the run, and shows it on the proposal and metrics pages. Proposals not started, not merged, merged too recently or too long ago aren't followed up (`tests/proposal_outcomes.rs`)
- [x] Resolved Sentry errors become proposals once, only for projects whose rules name test paths, and the agent's text leaves out variables and source lines. Starting one needs a person who may start runs, the text they read and their word on any hidden part; it starts once, as a build run whose scope is narrowed to the test paths, so a change outside them is rejected. A dismissed proposal can't be started (`tests/improvements.rs`)

### V5 Review loop and team workflow (done)

Today a change waiting for approval can only be approved. Nobody can turn it down or ask the agent to fix it, and nobody hears that it is waiting unless they open the console. V5 closes the loop between the agent and the people who review its work.

- [x] Decline or send back a change. A reviewer can decline a waiting change, which ends the run with their reason in the journal, or send it back with notes. Sending it back starts a new attempt, from the same seal, with the ticket and the notes as the task, under the rules in force when the attempt starts. Each attempt is scope-checked, verified and reviewed on its own, holds its own budget and gets its own candidate. The candidate binds the attempt and the notes it answers, so no approval carries over from an earlier attempt, even when the patch comes out the same. The rules cap attempts per run (three unless they say otherwise). Declining and sending back need a browser session and a role that may approve, as approving does. Each attempt is a run of its own, linked to the one it answers, and the runs list shows each change once (DECISIONS.md, 0050 and 0051)
- [x] Tell people when they're needed. When a change waits for someone who can approve it, a rule version waits for a second admin, a proposal waits to be started, or a run fails or is blocked, Tollgate tells the people who can act: by email, and in Slack or Microsoft Teams through an organization's or team's incoming webhook. A message carries the run's title, project, risk score and what is still needed, with a link to the console, and never the patch, the task or hidden text. Nothing can be approved from a message. Each person chooses which events reach them, and signed outbound webhooks send the same events to other systems (DECISIONS.md, 0052)
- [x] Services for checks. A project can declare the services its checks need, such as PostgreSQL or Redis, from images pinned by digest. Verification starts them beside its sandbox on a network that reaches nothing else, with credentials made for that run, and removes them after. Where the rules allow it, the agent gets its own copies, never verification's. Services are declared in the console, never read from the repository, and a sandbox driver that can't isolate them refuses the run
- [x] Agent scorecards. For each agent and model route, by project and overall: runs, the share delivered, the share approved on the first attempt, what became of delivered changes after audit (kept, reworked, reverted), cost per kept change and time to delivery, on the metrics page. Scorecards only report: they change no route and no rule (DECISIONS.md, 0054)

Acceptance tests:

- [x] A candidate binds its attempt and the notes it answers, so the same patch from a later attempt needs new approvals, and an approval for an earlier attempt is refused at approval and at delivery (`crates/tollgate-core/tests/candidate.rs`)
- [x] A declined run ends with who declined it and why, and can't be approved or delivered afterwards. A run sent back starts its next attempt from the same seal with the notes in its task. The attempt is scope-checked and verified again, approvals start from zero, and a run at its attempt cap can't be sent back. An API token can't decline or send back a change, and neither can someone who can't approve it. The run page shows every attempt with its notes and outcome (`tests/attempts.rs`)
- [x] A run waiting for approval tells the people who can approve it, and only them, on each channel they chose, and a rule version waiting for a second admin tells the admins who didn't propose it. Messages hold no patch, task or hidden text. Slack and Teams webhook addresses are stored encrypted and never logged, a failed message is retried and never holds up a run, and outbound webhooks are signed (`tests/notifications.rs`, against faked Slack, Teams and mail)
- [x] A check that needs PostgreSQL passes with the declared service. The service can reach neither the network nor the gateway, its credentials are made for the run and gone after it, the agent never reaches verification's services, and a project can't take its services from the repository (`tests/services.rs`, under Docker and on a worker)
- [x] Scorecards count each run once, under the agent and route that ran it, with its attempts and audit, and agree with the runs they summarize (`tests/scorecards.rs`)

### V6 Rules as code and compliance (done)

Rules live only in the console, the journal and evidence only in Tollgate's database, and every run of an agent takes the cheapest route the rules allow, so nothing ever tries the alternative. V6 answers the three open questions: teams that keep policy in git can propose rules from a repository, compliance teams get the record where they keep everything else, and the scorecards get a fair comparison to show.

- [x] Rules from a policy repository. An organization can link a repository on a connected code host, with a branch, as its policy repository: one JSON file per rule set, holding what a rule version says. The console lets an admin download any version as that file, to start the repository from. When a commit lands on that branch, Tollgate reads the files at that full commit ID and, for each rule set whose file changed, records a draft version with the commit it came from. A draft changes nothing: an admin reads how it differs from the version in force and proposes it, and a second admin approves it, as for any rule version, so whoever can push to the repository still can't put a rule into force alone. Only merged commits are read, never open pull requests. A file that doesn't parse, has a field Tollgate doesn't know or names a rule set that doesn't exist creates nothing and is reported. Rule sets are never created from the repository, and each rule set's page shows whether the version in force matches its file (DECISIONS.md, 0055)
- [x] Export the journal and evidence. A chief engineer can send an organization's record to a SIEM through an HTTPS event collector (Splunk, Datadog, Elastic, or any endpoint that takes signed JSON), or to an S3-compatible bucket. Each run's journal events go with their sequence numbers and hashes, so the receiver can check the chain, and each signed evidence statement goes with them, along with rule versions proposed, approved and put in force. Nothing exported holds the patch, the task, hidden text, tokens or keys. Events leave in order, at least once, each keyed by its hash so repeats can be dropped; a failed delivery is retried and never holds up a run, and the console shows how far behind each destination is and why it last failed. An organization's retention period locks exported objects for that long where the bucket supports object lock. Destination credentials are stored encrypted, never logged and never readable with an API token (DECISIONS.md, 0056)
- [x] Challenger routes. A level of the rules can name a challenger, an agent, a model route or both, and the share of build runs to send to it. Which runs go is drawn from each change's first attempt and the rule fingerprint, so nobody picks them, the same change always draws the same way, and every attempt of a change stays on its side. A challenger runs only where every level allows its agent, model, data class and sandbox and the budget holds; otherwise the run takes its usual route and the journal says why. Challenger runs go through the same gate, and their approvers see that a run is a challenger's. The scorecards set the challenger beside the usual route, on the same projects in the same window. They still only report: making the challenger the usual route is a rule change a second admin approves (DECISIONS.md, 0057)

Acceptance tests:

- [x] The challenger draw gives the same answer for the same change every time, sends close to the rules' share of a large set of changes, and never picks a challenger that any level's agents, models, data class or sandboxes refuse (`crates/tollgate-core/tests/routing.rs`)
- [x] A merged commit on the policy branch drafts a version for each rule set whose file changed, at that commit, and nothing else; nothing changes until one admin proposes the draft and another approves it, and the admin who proposed it can't approve it. An API token can't propose or approve a draft. A file that doesn't parse, has an unknown field or names a rule set that doesn't exist drafts nothing and is reported. An open pull request drafts nothing. The version in force records its commit (`tests/policy_repository.rs`, against a code host served over `file://`). Rule files are read only as regular files directly in the folder, links and files too large refused by name (`crates/tollgate-core/tests/policy.rs`)
- [x] A run's journal reaches the SIEM endpoint in order, signed, with hashes that verify as a chain, and its evidence and the organization's rule approvals go with it. A failed delivery is retried, a repeat carries the same key, and a destination that is down never holds up a run. Nothing sent holds the patch, the task, hidden text or a token. Objects in a bucket are locked for the organization's retention period. Destination credentials are stored encrypted and an API token can't read or change them (`tests/exports.rs`, against a faked SIEM and bucket)
- [x] A share of build runs goes to the challenger, the same change always draws the same way, and its sent-back attempts stay on its side. A challenger some level refuses is never used, and the journal says why. The run page marks a challenger's run, and the scorecards show the challenger beside the usual route; no route or rule changes because of them (`tests/challengers.rs`)

### V7 Personal accounts

Tollgate's main user is one developer looking after their own projects, on their own computer. They already pay for ChatGPT or Claude, and shouldn't need API keys on top. V7 lets their runs use those plans, within a weekly limit they set, without the agent or Tollgate's users ever getting hold of someone else's sign-in.

- [x] A person's own ChatGPT plan. Someone signs in at OpenAI from the Accounts page, and the Codex runs they start can then use their plan, on a route the rules allow. The gateway adds the sign-in to each request it has checked, only for OpenAI's own address. Each run has a token limit and each person sets a weekly one. Runs on a plan are measured in tokens, never shown as free (0058)
- [x] Claude Code on the person's own computer. Anthropic doesn't let other products hold a Claude sign-in or route requests through it, but anyone may run the unmodified Claude Code with their own. So Tollgate prepares the task on the person's computer, they run Claude Code there, and the change comes back through the same gate as any other. They set a weekly percentage of their plan that it may use (0059)
- [ ] A Codex run on a real ChatGPT plan. On 2026-12-21 OpenAI registered Tollgate, then said that the owner's free account can't be used in other apps, so no plan was connected. It needs an account whose plan OpenAI allows (0058)

Acceptance tests:

- [x] Only the person who connected a plan has runs on it, and those reserve no budget. Forged, replayed, expired and mismatched sign-ins connect nothing. The sign-in reaches only OpenAI, whatever address the route holds, and never a page, the journal or a sandbox. The run's limit and the weekly limit each stop a run, use that can't be read counts in full, and a refresh token is used once. A route edited during a run never changes who pays. Scorecards never show plan runs as free (`tests/chatgpt_plans.rs`, `crates/tollgate-core/tests/plan.rs`; the real Codex CLI in `tests/agent_images.rs`)
- [x] Claude Code runs on a person's computer only where the rules allow it, and never as a worker's job, a reviewer or a challenger. None of Tollgate's secrets or model keys reach it. Only the change comes back, and it passes the scope check, the sandboxed checks and approval like any other. It stops at the share of the week the person set. A run can be left and picked up again, given up, or ends after seven days. It is never shown as free (`tests/own_computer.rs`, with a stand-in for Claude Code; `crates/tollgate-core/tests/own_computer.rs`)

### V8 Working alone

One developer looking after their own projects holds every role. A rule that needs a second person would stop them for good, and setting Tollgate up shouldn't take a demo's people or commands with ten options. V8 takes them from an empty database to their first approved change, without loosening anything for a team.

- [x] Approving your own rule changes, only while you are the whole organization. The trust core decides, the version is marked as self-approved for good, and a second admin is needed again as soon as someone joins (0060)
- [x] Setting up from a link. `tollgate:setup` prints a signed link that makes the first account, its organization and starting rules, for an hour and only until someone has an account (0060)
- [x] Adding a project in the console, for someone alone: a folder on their computer, read to suggest the check, the protected paths and an image, or a repository on a connected code host. The image is pinned by digest, and its rules go in force with it (0060)
- [x] Taking a change home. A change to a project in a folder ends as a patch; its run's page gives one command that puts it on a branch there (0060)
- [x] A full run on live services, on 2026-12-21: from an issue on the real GitHub, through Claude Code on a real Claude plan and the sandboxed checks, to a draft pull request that holds exactly the approved bytes on the commit the run started from. Another run ended as a patch for a project in a folder. OpenAI is a separate item, under V7.
- [x] A release with all of this: [v1.0.0-beta.1](https://github.com/yousefkadah/tollgate/releases/tag/v1.0.0-beta.1) (0064)

Acceptance tests:

- [x] Someone alone approves the version they proposed, and the database, the journal and the page say it was their own approval. Once someone joins, or with single sign-on, they can't, also for a change proposed before. Being alone gives nobody a role they don't have, and an API token can do none of it. The setup link works once, and not without its signature. A slip in a new project is explained beside its field and leaves nothing behind. One person goes from an empty database to a delivered change (`tests/solo.rs`, with a stand-in for Claude Code; `crates/tollgate-core/tests/solo.rs`)

### V9 Setup helper

Even alone, setting Tollgate up means finding nine pages in the right order. V9 shows the way, and lets people say what they want in their own words, without giving an AI any power over the settings.

- [x] A guide from the account to the first approved change: what is done, what comes next and one button that opens it. It needs no AI (0061)
- [x] A helper on every page that answers questions and fills in forms: services, projects, models, stricter rules, shared channels and a run's task. The person reads the form and sends it. It explains why a form was refused. It never sees a token or code, and can't save, approve or loosen anything (0061)
- [ ] The helper tried with a real model. So far a stand-in has answered. It needs an API key, or a ChatGPT plan OpenAI allows.

Acceptance tests:

- [x] The guide follows what is there and ends with the first approval. Only a chief engineer in a browser session can ask the helper. A form it fills in opens on its own page with only allowed fields; a made-up address, a secret, a looser rule or an existing name is sent back once and then held back. Rules it drafts add to the version in force. A message with a secret is neither stored nor sent, and the setup it is told holds no token or email address. Calls count against the weekly limit or the monthly budget, and stop there (`tests/helper.rs`, `crates/tollgate-core/tests/helper.rs`)

### V10 Connect by allowing it

Pasting tokens is the slowest and riskiest part of the setup. V10 connects a service by allowing Tollgate there, and makes the Integrations page show what is connected at a glance.

- [x] One click for GitHub: it makes a private app with only the permissions Tollgate uses, the person chooses the repositories, and the key goes straight to Tollgate (0062)
- [x] A new Integrations page: what is connected, what isn't, and a panel for each other service that opens the right page there. Any service can be disconnected (0062)
- [x] What is connected stands first and names the projects that use it, and Disconnect says what stops before it happens (0092)
- [x] A project on GitHub is picked from the repositories the connection reaches, with its branch filled in (0062)
- [x] Tollgate looks inside a repository on GitHub before adding it, as in a folder, so the check and the protected paths fit what is there. The live run showed why: the form suggested `tests/**` for a repository whose tests are in `test/` (0062)
- [x] The one click tried with the real GitHub, from a Tollgate on `localhost`: it made the app, handed over the key and came back connected (2026-12-21)
- [ ] One click for Azure DevOps, with no setup first, as Sentry, GitLab and Linear have it (V44). Connecting by going there is built (V14); the owner has to register Tollgate once at Microsoft, and add the public ID to `BUILT_IN`

Acceptance tests:

- [x] Each connection names the projects that use it and what for, and none of another organization or a removed one (`tests/connect_services.rs`)
- [x] Allowing Tollgate on GitHub connects it without a token, and no page shows the key. An answer that is forged, late, used before, another person's or for another organization is refused, and an installation named in the address isn't believed. The earlier connection works until the new one does. Only a chief engineer in a browser session connects or disconnects. A repository's own test folders are the ones suggested, and one that can't be read is explained (`tests/connect_github.rs`, `crates/tollgate-core/tests/connect.rs`)

### V11 Dashboard

The first page should say what to do now, not only what there is.

- [x] A dashboard as the first page: what waits for the person, runs under way, the last two weeks, deliveries, and what is used of plans and budgets (0063)
- [x] The menu down the left side, as in Laravel's starter kits, with Tollgate's own components: it shrinks to icons and slides in on a phone (0063)

Acceptance tests:

- [x] A change is listed as waiting only for someone who may approve it now, a rule version never for whoever proposed it, a run only for the person whose computer it needs. Another organization's work shows nowhere, and the budget only to people who manage it. A delivery counts on the day it was made, also after its merge

### V12 Live map

People should see at a glance where they stand, where each agent is and what happened in the loop they set.

- [x] Each run's page draws the run on a map, with every step's story and the loop its own rules set (0065)
- [x] The dashboard draws the whole system and every agent, with what runs by itself and what needs a person (0065)

Acceptance tests:

- [x] A run shows the loop of the rules it started under, also after they changed, and still opens when they no longer read. Only the person whose Claude plan pays sees how much of their week is used. The dashboard places each run where its journal says it is, tells an agent nobody has opened yet from one at work, and shows only the person's own organizations and never a token or an address of a connected system (`tests/live_map.rs`)

### V13 Autopilot

A step toward development that runs by itself: Tollgate starts the work people marked, and sends failed checks back to the agent, while a person still approves every change. Shipping a change with nobody approving it is not part of this; it changes Tollgate's promise and needs its own decision.

- [x] The rules can let Tollgate try a change again when its required checks failed, told what failed, within the attempts a change gets. Off unless some level turns it on, and any level can say never (0066)
- [x] The rules can let tickets marked with a label start by themselves, in the name of the person who switched it on for a project, a few at a time (0066)
- [x] An Autopilot page shows both switches for each project, what was found and why a ticket waits, and links to the rules with the switch already set. The live map and each run's page show what started by itself (0066)
- [x] `serve` runs the timed jobs itself, so a Tollgate that runs only `serve` checks merges, audits, follows up and exports with no cron entry (0067)
- [x] Both switches work with Claude Code on a person's own computer: Tollgate prepares the run, tells them, and waits for them to open it (0068)

Acceptance tests:

- [x] Nothing is retried, read or started until the rules allow it. A failed check starts the next attempt from the same commit, for the same person, told what the check printed, which never reaches an AI reviewer or the journal, and nobody is called to the attempt that failed. A change the gate refused, the same change handed in again, the last attempt the rules allow, rules turned off since and a person who lost the right to start runs all stop it, with the reason in the journal and the person told. The next attempt still waits for a person and its candidate binds what it was told (`tests/automatic.rs`)
- [x] A marked ticket starts once, as a build run in the name of whoever switched it on, and the next only once the first change has ended. Tickets from outside the team, from bots, from an unknown author or hiding text wait for a person, also on their dashboard; one a person already ran is not started again. Only someone who may start runs, in a browser, may switch it on, with an agent the rules allow; anyone with the role may switch it off. GitHub, GitLab, Jira Cloud and Linear say who wrote each ticket. `serve` looks every minute, and `tollgate:start-marked` does the same (`tests/marked_tickets.rs`)
- [x] With Claude Code on a person's own computer, a marked ticket becomes a run that waits for whoever switched it on and tells only them. The terminal names the ticket before Claude Code opens. Failed checks offer the next attempt in the same terminal, or leave it waiting, and the change still waits for approval. Rules that stop allowing people's own computers stop further attempts (`tests/own_computer.rs`)
- [x] `serve` starts the scheduler once at the start of each minute, and every job is marked to run on one runner a minute, so a cron entry or a second server beside it runs nothing twice. No job runs less often than hourly, so a computer asleep at midnight catches up within an hour of use (`tests/scheduler.rs`)

### V14 Every service like GitHub

- [x] GitLab, Linear, Azure DevOps and Sentry connect by allowing Tollgate there and coming back, with no token to copy (0069)
- [x] Every connection is tried before it is kept, shows whose it is and what it reaches, and is asked again daily (0069)
- [x] Repositories on GitLab, Azure DevOps and Bitbucket are picked from a list and read before they are added (0069)
- [ ] Each sign-in tried with the real service

Acceptance tests:

- [x] Going there and coming back connects; a forged, late, reused or other person's answer doesn't. Access is renewed once when two runs need it. A refused token is explained and the earlier connection stays. Repositories are listed and read on every code host (`tests/connect_services.rs`)

### V15 Follow up on pull requests

The loop goes on after delivery, and a person still approves every change.

- [x] Where the rules say so, a failed check or a team member's comment on a delivered pull request starts another attempt that is told so, also with Claude Code on a person's own computer (0070)
- [x] Once approved, that attempt goes to the same pull request as one more exact commit, on every code host (0070)
- [ ] Tried with a real pull request on each host

Acceptance tests:

- [x] Off by default, and then the host isn't asked. One attempt starts, told the failed checks and the team's comments; outsiders, bots and hidden text are held, and nothing is told twice. It waits for running checks and unfinished reviews, stops at the attempts allowed, and never writes over commits someone added. The approved attempt lands on the same request and the earlier run ends as updated (`tests/request_follow_ups.rs`, `crates/tollgate-core/tests/automatic.rs`)

### V16 A guide to each change

- [x] An agent explains each verified change as a simple flow and a performance flow, above its files (0072)
- [x] It works by rule in the sandbox, and with a person's own Claude plan without one
- [x] The command was tried with the real Claude Code on a delivered change
- [x] Say which related projects a change may affect (V18)

Acceptance tests:

- [x] A guide out of format is no guide, and no reviewer can take its writer's name (`crates/tollgate-core/tests/guide.rs`)
- [x] A guide, or its failure, leaves the score, the requirements and the confirmation code as they were (`tests/reviewers.rs`, `tests/own_computer.rs`)
- [x] The person's Claude Code gets only reading tools and none of Tollgate's secrets, leaves nothing behind, and only the requester sees the command (`tests/own_computer.rs`)

### V17 Checks other services run

- [x] Each delivered run's page shows every check on its pull request, on every code host (0073)
- [x] Rules name checks that must pass, and Tollgate's own status waits for them
- [x] A request opens ready or as a draft: ready for one person alone, a draft in a team, or as the rules say
- [ ] Tried with a real security scanner

Acceptance tests:

- [x] Only a pass counts; a missing, skipped or unread check doesn't; a level can only add (`crates/tollgate-core/tests/request.rs`)
- [x] The status goes from waiting to failed to passed with the named checks, and back to waiting when the host stops answering; checks show without any rule; someone alone opens ready (`tests/request_follow_ups.rs`)

### V18 Projects that use each other

- [x] People link projects of one organization, and the Projects page draws how they fit together (0074)
- [x] A change's page names the projects that use the changed one, and its guide says what the change may mean for each
- [x] One click starts the run that follows there, with the task written for a person to read and edit
- [x] Changes to several projects that belong together merge in order, each approved by itself (0075, instead of one approval for the set)
- [x] Tried with two real projects on GitHub: the second change's status waited, and passed by itself once the first merged

Acceptance tests:

- [x] The writer is told the projects by name, and an answer that says more than it may is refused (`crates/tollgate-core/tests/guide.rs`)
- [x] A change names the projects that use it and offers the task; only whoever may propose rules links projects, and never across organizations (`tests/related_projects.rs`)
- [x] The status of a change waits until the one it follows merged, through its attempts, fails when that one stops, and passes once a person lets go (`crates/tollgate-core/tests/request.rs`, `tests/change_sets.rs`)
- [x] Every project has one place on the map, also in a circle (`resources/js/components/projects/columns.test.ts`)

### V19 Suggestions for how projects are built

- [x] A person's own Claude Code reads the projects they pick together, maps each one's parts and suggests changes (0076)
- [x] The next study is told the links between projects and what became of earlier suggestions
- [x] One click opens the start page with the task written, for a person to read, change and start
- [x] Studies in the sandbox with an agent the rules name, for organizations that keep code off people's computers (0077)
- [x] The agent knows which files the rules keep from agents, and a change that needs them is marked for a person (0078)
- [x] Tried on three real projects with the real Claude Code, on a person's computer
- [ ] Tried in the sandbox with a real model
- [x] A release with V9 to V19: [v1.0.0-beta.2](https://github.com/yousefkadah/tollgate/releases/tag/v1.0.0-beta.2)

Acceptance tests:

- [x] An answer out of format, or about a project that wasn't given, is no study (`crates/tollgate-core/tests/structure.rs`)
- [x] The agent gets the source and reading tools, and none of Tollgate's secrets; nothing starts by itself and nothing stays on the computer (`tests/studies.rs`)
- [x] Only someone who may start runs asks for a study or decides on a suggestion, one suggestion is one run, and a reason for turning one down reaches the next study (`tests/studies.rs`)
- [x] Rules that keep code in the sandbox allow no study on a person's computer (`tests/studies.rs`)
- [x] In the sandbox, the agent gets every project read-only, under the strictest of their rules, and one that changes a file or answers badly leaves no study (`tests/sandbox_studies.rs`)
- [x] No run starts from a suggestion whose files the rules keep from agents (`tests/studies.rs`)

### V20 The first list from the research

What developers and companies ask for that Tollgate lacked, and could have within days.

- [x] A project's name, branch, image and data class can be changed, and a project removed and brought back (0079)
- [x] A run that is queued or at work can be stopped, here or on a worker (0080)
- [x] Without Docker, the quickstart, a run and a worker say so in plain words
- [x] Agents in Docker Engine on Linux reach the model gateway with the server on loopback (0081)
- [x] A later attempt shows what is new since the last one, and AI findings stand at their line (0082)
- [x] Claude's 5-hour limit is watched beside the weekly one, and its person is told when a limit is reached or resets (0083)
- [x] The first release's page points to the newest one, and GitHub takes private vulnerability reports
- [ ] An agent tried through the gateway on a real Linux computer

Acceptance tests:

- [x] Only who may add projects may change or remove one, runs keep the image they started with, and nothing of a removed project is lost (`tests/project_changes.rs`)
- [x] A stopped run ends at once and for good, its sandbox is gone within seconds, and it can't spend any more (`tests/stopping.rs`, `crates/tollgate-core/tests/sandbox.rs`, `crates/tollgate-core/tests/e2b.rs`)
- [x] A container Docker couldn't start gives Docker's reason, and nothing is made or claimed without Docker (`tests/quickstart.rs`, `tests/runs.rs`, `tests/workers.rs`)
- [x] A server on loopback is reached by a run's relay alone, and a gateway nobody can reach is refused before the agent starts (`crates/tollgate-core/src/sandbox/forward.rs`, `crates/tollgate-core/tests/sandbox.rs`)
- [x] A file is the same only with the very same change, and a line is known only in the same place (`resources/js/components/changes/patch.test.ts`, `tests/attempts.rs`)
- [x] Claude Code stops at the share of either limit, a used-up plan stops nobody, and only its person is told, once (`tests/own_computer.rs`)

### V21 Model keys go where they belong

- [x] Whoever runs the server names the variables that hold a model key and the servers each goes to; routes pick among them (0084)
- [x] The Models page lists each key, where it goes and whether it is set

Acceptance tests:

- [x] A key goes only to a server named for it, however the address is written, and Tollgate's own secrets are never one (`crates/tollgate-core/tests/model_key.rs`)
- [x] A route is refused on save, and again before each call if it was changed since; no run is sent to it, and no redirect takes the key along (`tests/model_routes.rs`)

### V22 Tollgate helps people add their projects

- [x] A skill for the owner's own Claude Code reads their projects and prepares them, in the order to start with (0085)
- [x] Tollgate builds each image from the committed files and tries the checks in the sandbox before anyone adds the project
- [x] The Projects page shows what was prepared, how it was tried and where changes will go, and adds it with one click
- [x] The projects on a road in their order, each try step by step while it runs, and a simulator of what a project's rules do with a good, a broken and a forbidden change
- [x] Words to copy for each project, so the same Claude Code explains it, fixes it or changes it
- [ ] The same for a team, and for a Tollgate on another computer

Acceptance tests:

- [x] Nothing is a project until its owner adds exactly what they read, and never one whose checks fail or prove nothing (`tests/project_suggestions.rs`, `crates/tollgate-core/tests/verification.rs`)
- [x] An image never holds a file Git ignores, and a sign-in in a remote's address is neither shown nor stored (`tests/project_suggestions.rs`)
- [x] A prepared project can be read back, changed and handed in again without losing its place (`tests/project_suggestions.rs`)
- [x] The simulator says what the try found, also when no check notices broken code (`resources/js/components/projects/simulation.test.ts`)
- [x] The skill's own example is one Tollgate reads, and one click gives it to Claude Code (`tests/project_suggestions.rs`)

### V23 An AI at every step

- [x] Questions that fit each page and where a run stands, one press away (0086)
- [x] The owner's own Claude Code reads how things stand, a run, a version of the rules, proposals or the numbers, and answers beside the page
- [x] It fills in a task, stricter rules or the notes to send a change back with, for the person to read and send
- [x] Tried with the real Claude Code: a change explained, notes written, missing rules found, and a planted order in a ticket reported
- [ ] The same for a team

Acceptance tests:

- [x] What someone else wrote is quoted line by line, and what approving takes isn't there (`crates/tollgate-core/tests/helper.rs`, `tests/claude_help.rs`)
- [x] Nothing it hands in is saved, sent or approved, and what the trust core refuses never reaches the page (`tests/claude_help.rs`)
- [x] Only someone alone can have it, and code the rules keep from it stays out (`tests/claude_help.rs`)
- [x] Every page has questions, and none holds what someone else wrote (`resources/js/components/helper/asks.test.ts`)

### V24 Repositories that link to others

- [x] A repository with submodules, or with work trees committed by accident, can be a project (0087)
- [x] The links stay out of every copy, stay as they are in every change, and are shown before a project is added and on every run
- [x] Tried from start to end on a repository with three such links: prepared, added, one change delivered with the links untouched, one stopped at the gate
- [ ] Checks that need a submodule's files

Acceptance tests:

- [x] The copy leaves links out and names them, and nothing at, inside or in place of one gets through, in any letter case (`crates/tollgate-core/tests/submodules.rs`, `crates/tollgate-core/tests/random_inputs.rs`)
- [x] A run says what it left out, tells its agent, and stops a change inside a link (`tests/submodules.rs`)
- [x] A prepared project with links can be tried, and says whether they look like an accident (`tests/submodules.rs`)
- [x] A path a repository made up never becomes a command (`resources/js/components/projects/removal.test.ts`)

### V25 A team on one task

- [x] A lead splits a task into parts, a person reads the plan and starts it, and several agents work at once (0088)
- [x] The parts become one change, which is checked, approved and delivered like any other
- [x] The run's page draws the team: who does what, where each one is, and what they made together
- [x] It works on a person's own Claude plan with one command, in the sandbox and on workers
- [x] A failed or sent-back team change goes on with one agent, from the joined change

Acceptance tests:

- [x] A plan whose parts could meet, reach outside the rules or don't read exactly is no plan (`crates/tollgate-core/tests/team.rs`)
- [x] Joined parts are exactly what each part changed, and nothing a part doesn't own gets in (`crates/tollgate-core/tests/team.rs`, `crates/tollgate-core/tests/random_inputs.rs`)
- [x] A team's change waits for one approval, and is checked against the whole scope and every check (`tests/teams.rs`)
- [x] A part never waits for approval, is never delivered and never counts as a run of its own in the numbers (`tests/teams.rs`)
- [x] A part that fails stops the team, and stopping the team stops every part (`tests/teams.rs`)
- [x] A step that was cut short goes on with the parts it had made, and a stop leaves no part at work, whenever it comes (`tests/teams.rs`)
- [x] The rules cap a team at the lowest level's number, and a rule that isn't there changes no fingerprint (`tests/teams.rs`)
- [x] On workers, no machine that ran one of the agents runs the checks (`tests/teams.rs`)
- [x] On a person's own computer, the parts can edit their folder and run nothing (`tests/teams.rs`)

### V26 A separate test writer

- [x] One agent writes the tests from the task, before another writes the code, and one change waits for one approval (0089)
- [x] The rules say where tests are, keep every coder off them, and can ask for a test writer in every run
- [x] The tests are tried without the code, and the page shows which checks failed before it and pass with it
- [x] The run's page draws both agents and the wall between them, also in a team
- [x] It works on a person's own Claude plan with one command, in the sandbox and on workers

Acceptance tests:

- [x] A test writer can change only places for tests, and nobody who writes code can change, add or delete one, whatever its letter case (`crates/tollgate-core/tests/test_writer.rs`, `crates/tollgate-core/tests/random_inputs.rs`)
- [x] A protected path is kept from the test writer too, and a run that could write no tests doesn't start (`crates/tollgate-core/tests/test_writer.rs`, `tests/test_writer.rs`)
- [x] The coder finds the tests in its copy, and the change that waits for approval holds both sides (`tests/test_writer.rs`)
- [x] A coder that touches a test ends the run (`tests/test_writer.rs`)
- [x] The checks run on the tests alone, and that result never stops or passes a run (`tests/test_writer.rs`)
- [x] After failed checks the tests stay as they are, and after a person's notes the test writer goes first (`tests/test_writer.rs`)
- [x] The test writer is never told what the failed checks printed (`tests/test_writer.rs`)
- [x] A level can ask for a test writer in every run, and a rule that isn't there changes no fingerprint (`tests/test_writer.rs`)
- [x] In a team, the test writer goes first and no part gets a place for tests (`tests/test_writer.rs`)
- [x] On workers, no machine that ran one of the agents tries the tests (`tests/test_writer.rs`)
- [x] On a person's own computer, one command has the tests written and then opens the coder (`tests/test_writer.rs`)

### V27 Follow each project

- [x] One switcher narrows every page to a project, and the choice stays from page to page (0090)
- [x] The switcher shows where something waits for a person, can be searched, and keeps pinned projects first
- [x] Every run, proposal, ticket and set of rules carries its project's mark
- [x] The dashboard of all projects shows a card for each, and the one that needs you first
- [x] The dashboard of one project is its home: what waits, its rules and the projects it works with

Acceptance tests:

- [x] The address or the session names the project, and Runs, Proposals, Autopilot, Structure, Rules and Metrics list only its things (`tests/project_choice.rs`)
- [x] A quiet project's runs are listed however many another project has (`tests/project_choice.rs`)
- [x] A project the person can't see, a removed one and one that never was all read the same, and show every project (`tests/project_choice.rs`)
- [x] A page that refreshes itself doesn't change what is remembered (`tests/project_choice.rs`)
- [x] The narrowed dashboard still says where else something waits for the person (`tests/project_choice.rs`)
- [x] Rules show the organization's, the team's and the project's own, and no other project's (`tests/project_choice.rs`)
- [x] Marks are unique in an organization and don't change when a project is added or removed (`resources/js/components/projects/marks.test.ts`)

### V28 Lessons for the next run

- [x] An agent that made a change can leave a few short lessons about the project (0091)
- [x] They wait for a person once the change is approved and delivered, who keeps, rewords or dismisses each
- [x] Every later agent on the project is told the kept ones below its task, and each run's page shows what its agents were told and what they left
- [x] A later run can say that one no longer holds
- [x] The Lessons page draws the loop, plays what happens when something goes wrong, and shows the exact words the next agent reads
- [x] Ask AI can word one, and the rules can turn them off
- [x] It works in the sandbox, on workers, in a team and on a person's own Claude plan
- [ ] Tried with a real model. So far scripted agents have left them
- [x] A release with V20 to V28: [v1.0.0-beta.3](https://github.com/yousefkadah/tollgate/releases/tag/v1.0.0-beta.3)

Acceptance tests:

- [x] What an agent leaves is read strictly: a few, short, on one line, with no secret, web address or hidden character, and one that can't be passed on takes no other with it (`crates/tollgate-core/tests/lesson.rs`)
- [x] A lesson counts only while its change is checked, delivered and not taken back (`crates/tollgate-core/tests/lesson.rs`, `tests/lessons.rs`)
- [x] A lesson reaches the next run once a person kept it, and not before (`tests/lessons.rs`)
- [x] An agent in the sandbox leaves one and the next agent reads it (`tests/lessons.rs`)
- [x] Only who may approve the project's changes decides, in the browser (`tests/lessons.rs`)
- [x] The same lesson is decided about once (`tests/lessons.rs`)
- [x] A refused lesson is named in the journal by its reason, never by its text (`tests/lessons.rs`)
- [x] A run that says a lesson no longer holds marks it for a person and changes nothing itself (`tests/lessons.rs`)
- [x] Agents that share a task leave theirs to the run they share (`tests/lessons.rs`)
- [x] Any level of the rules turns lessons off, and a rule that isn't there changes no fingerprint (`tests/lessons.rs`)
- [x] On a person's own computer the lessons come back beside the change and are no part of it (`tests/own_computer.rs`)
- [x] Ask Claude Code reads the lessons and words one, and saves nothing (`tests/claude_help.rs`)

### V29 Several accounts on one code host

- [x] An organization connects several GitHub, GitLab, Azure DevOps or Bitbucket accounts side by side (0093)
- [x] Each project goes through its own account, and so does the repository the rules are read from
- [x] The Integrations page has a card for each account, draws which projects go through which, and lists those without one
- [x] A new project is picked from an account's repositories, and a project's page can move it to another
- [ ] Tried with two real accounts. So far the tests use a stand-in for GitHub

Acceptance tests:

- [x] A second account joins the first, and neither its token nor its projects change (`tests/several_accounts.rs`)
- [x] A token goes only to the connection the person put it on (`tests/several_accounts.rs`)
- [x] Each project is read and delivered with its own account's token (`tests/several_accounts.rs`)
- [x] Disconnecting one moves no project to the other (`tests/several_accounts.rs`)
- [x] A project without an account takes up one that owns its repository, and no other while there are several (`tests/several_accounts.rs`)
- [x] An app carries nothing of another account, nor a connection anything of another organization (`crates/tollgate-core/tests/connect.rs`, `tests/several_accounts.rs`)
- [x] Only a chief engineer moves a project, to an account that can read it, and the journal says so (`tests/several_accounts.rs`)
- [x] A ticket is read with the account that owns its repository (`tests/several_accounts.rs`)
- [x] The same name on another server is another account, and takes up nothing of the first (`tests/several_accounts.rs`)
- [x] An app doesn't take the place of a token that carries more (`tests/connect_github.rs`)
- [x] Trackers and signals are still connected once (`tests/several_accounts.rs`)

### V30 Start in the terminal

- [x] With no run waiting, `tollgate:claude` asks for the project and the task, starts the run and opens Claude Code (0094)
- [x] A task is typed or pasted, also one of many lines
- [x] The page Your accounts gives the command to copy
- [x] A release with V29 and V30: [v1.0.0-beta.4](https://github.com/yousefkadah/tollgate/releases/tag/v1.0.0-beta.4)

Acceptance tests:

- [x] The run it starts is its person's, passes the same gate, and nothing is approved (`tests/own_computer.rs`)
- [x] It offers only projects that person may start runs on and whose rules allow it (`tests/own_computer.rs`)
- [x] Where several people have an account it never guesses who is there, and opens nobody else's run (`tests/own_computer.rs`)
- [x] Hidden text is shown before the run starts, and Claude Code doesn't get it (`tests/own_computer.rs`)
- [x] What the rules refuse, or code that can't be read, is said there (`tests/own_computer.rs`, `crates/tollgate-core/tests/seal.rs`)
- [x] With nobody to ask, or without Claude Code, it starts nothing (`tests/own_computer.rs`)
- [x] A paste arrives whole however the terminal cuts it, and steers nothing (`src/console/task_box.rs`)

### V31 People, ways in and who did what

- [x] A People page: invite someone, change what they may do, remove them, with a picture of what each role may do (0095)
- [x] Giving someone a say takes a second person, who reaches them with a code of their own (0095)
- [x] A project can be for the people it names, and isn't there for anyone else (0096)
- [x] API tokens end, and can be seen and cancelled. A sign-in through the company ends after hours (0097)
- [x] A second step after the password: an authenticator app, or codes to put away (0098)
- [x] Where a model gets the code takes two people (0099)
- [x] An Activity page: who did what, from the journals (0100)
- [ ] Tried by a team of real people, with their own identity provider

Acceptance tests:

- [x] The core says which roles are a say, who agrees, and that someone stays in charge (`crates/tollgate-core/tests/people.rs`)
- [x] The link and the code are with two people, a code ends after five wrong ones, and whoever is removed leaves no way in (`tests/people.rs`)
- [x] Nothing of a limited project shows on any page, or through the API, to someone it doesn't name (`tests/project_people.rs`)
- [x] A token ends on its date and when it is cancelled (`tests/api_tokens.rs`)
- [x] The identity provider vouches for a day at most, and no password goes around it (`tests/single_sign_on.rs`)
- [x] A password alone doesn't open an account with a second step, and a code opens once (`crates/tollgate-core/tests/second_step.rs`, `tests/two_steps.rs`)
- [x] No code goes to a new address until a second person agrees to what they read (`tests/model_routes.rs`)
- [x] The Activity page says who did what, only to those who may read the journal, and says when it was changed (`tests/activity.rs`)

### V32 On a server

- [x] An image for the server with every release, a Compose file with `https` and Postgres, and a service for one Linux machine (0101)
- [x] `tollgate:server-settings` writes the settings, with new keys
- [x] A backup every day in one file, shown on the Exports page, and a warning when they stop (0102)
- [x] `tollgate:restore` puts one back into an empty Tollgate, and says what that brings back
- [x] It waits then, until a chief engineer lets it go on from the dashboard
- [x] A guide: [SERVER.md](SERVER.md)
- [ ] Tried on a real server on the internet, with workers on other machines

Acceptance tests:

- [x] The release starts the Compose file with the image it is about to publish, makes an account over `https`, backs it up and puts it back into an empty one (`deploy/try.sh`)
- [x] Everything comes back, on SQLite and Postgres: people, runs, journals, delivered changes (`tests/backups.rs`)
- [x] A backup that is damaged, changed, of another kind of database, of a newer version or with another key is refused and changes nothing (`tests/backups.rs`)
- [x] What was put back starts nothing, sends nothing and renews nothing until then, and gives no run a number that was used since (`tests/backups.rs`, `tests/connect_services.rs`, `tests/chatgpt_plans.rs`)
- [x] Only known names are answered and only named proxies are believed, and agents reach the gateway in production (`tests/server.rs`)

### V33 What 1.0 promises

- [x] [STABLE.md](STABLE.md) says what stays the same in every 1.x (0103)
- [x] `GET /api/version` answers with Tollgate's version
- [x] A release with V31 to V33: [v1.0.0](https://github.com/yousefkadah/tollgate/releases/tag/v1.0.0)
- [ ] An outside review of the threat model

Acceptance tests:

- [x] A database of 1.0.0-beta.4 is updated and goes on, on SQLite and Postgres: people, rules, a delivered change with its evidence, a secret and a token (`tests/promise.rs`)
- [x] The API's fields, the modes and statuses, and what a rule document hashes to stay as they are (`tests/promise.rs`)
- [x] Every command and setting the guides name exists (`tests/promise.rs`)

### V34 Big repositories

- [x] The page of a waiting change goes by the list made when its source was sealed (0104)
- [x] Approving answers while the change is delivered
- [x] The core reads files on several threads
- [x] A run's patch is built from the changed files alone, with the same bytes (0105)
- [x] A file may take a folder's place or change its name in letter case alone, and the computer's own Git attributes don't count (0107)
- [x] A release with V34: [v1.1.0](https://github.com/yousefkadah/tollgate/releases/tag/v1.1.0)

Acceptance tests:

- [x] The page leaves the sealed files unread, and approving reads them and refuses a changed one (`tests/approvals.rs`)
- [x] A damaged or missing list changes nothing the page shows, and a changed patch gets no code (`tests/approvals.rs`)
- [x] A source changed after the approval is not delivered (`tests/approvals.rs`)
- [x] Approving answers while the change is still being delivered (`tests/closed_pages.rs`)
- [x] A kept list is the sealed tree or is refused, whatever bytes it has, and many files are read whole (`crates/tollgate-core/tests/seal.rs`, `crates/tollgate-core/tests/random_inputs.rs`)
- [x] For random trees and changes the patch has the bytes it had when every sealed file went into it, or both ways refuse (`crates/tollgate-core/tests/random_inputs.rs`)
- [x] A patch with every kind of change keeps the digest it had in 1.0.0 (`crates/tollgate-core/tests/verification.rs`)
- [x] A sealed file or a work tree that changed gets no patch, before the files are copied or after (`crates/tollgate-core/tests/verification.rs`, `crates/tollgate-core/src/patch.rs`)
- [x] A file in place of a folder and a rename in letter case alone give a patch that applies, also carried on, joined and back from a worker (`crates/tollgate-core/tests/verification.rs`, `crates/tollgate-core/tests/test_writer.rs`, `crates/tollgate-core/tests/team.rs`, `crates/tollgate-core/tests/bundle.rs`)
- [x] The patch stays the same whatever Git attributes the person who runs Tollgate has (`crates/tollgate-core/tests/verification.rs`)
- [x] Such a change is delivered to GitHub and GitLab, and the take-home command puts it on a branch (`tests/code_hosts.rs`, `tests/solo.rs`)

### V35 Ready security lists

- [x] Eight lists in plain words, from login to forms (0106)
- [x] The agent gets the lists its task touches, and a person can add one
- [x] Another agent goes through the points of a change, by a rule or on someone's own Claude plan
- [x] Whoever approves ticks each open point, and one click has the agent fix them
- [x] A check-up of a project they already have, with a run to fix each open point
- [x] A Security page with the lists and a picture to try a task with
- [ ] Lists of an organization's own
- [x] A release with V35: [v1.1.0](https://github.com/yousefkadah/tollgate/releases/tag/v1.1.0)

Acceptance tests:

- [x] The words find the lists in a task and in a change, and leave alone what only looks alike (`crates/tollgate-core/tests/security.rs`)
- [x] An answer speaks only of the points it was asked about, and one it leaves out counts as open (`crates/tollgate-core/tests/security.rs`)
- [x] The agent is told the lists of its task, and the page says when only the change showed one (`tests/security.rs`)
- [x] An open point asks for the approvals the rules say, and nobody approves without ticking it (`tests/security.rs`)
- [x] A check that fails counts as not looked at (`tests/security.rs`)
- [x] A person's own check is kept with its change, adds no approval and has to be looked at (`tests/security.rs`)
- [x] A check-up suggests what is open, the worst first, and a click starts the run that fixes it (`tests/security.rs`)

### V36 Live road

- [x] One picture on the dashboard: projects as garages, runs as trucks, the person as the gate (0108)
- [x] Every place and truck can be pressed, answers a question and offers the next step
- [x] How long a step usually takes, and which run is slower than that
- [x] What was turned back this week, why, and trying it again
- [x] What happened since the person last looked
- [ ] Tried by the person it is for, on their own runs
- [x] A release with V36: [v1.2.0](https://github.com/yousefkadah/tollgate/releases/tag/v1.2.0)

Acceptance tests:

- [x] A run turned back stays a week with its reason, and only for who may see it (`tests/live_road.rs`)
- [x] A step's usual time needs three runs, and leaves out teams and runs on one's own computer (`tests/live_road.rs`)
- [x] Trying again fills in the task, the way it ran and why it stopped, and starts nothing (`tests/live_road.rs`)
- [x] A run tried again is no longer turned back, and only one of the same project that stopped can be (`tests/live_road.rs`)
- [x] What went out says when, whatever is read about it later (`tests/live_road.rs`)
- [x] Every run stands in one place, a queue closes up, and what has room nowhere is counted (`resources/js/components/road/traffic.test.ts`)
- [x] A truck gets from every place to every other, and arrives (`resources/js/components/road/traffic.test.ts`)
- [x] A press finds what is under it from every side (`resources/js/components/road/traffic.test.ts`, `resources/js/components/road/camera.test.ts`)
- [x] News is what happened while away, what waits first (`resources/js/components/road/news.test.ts`)

### V37 After the approval

- [x] The run's page looks in the folder and says how far the change is, up to the merge (0109)
- [x] One next step at a time, with its command, or a button that opens the form for the request on the code host
- [x] On the code host it says what is left in three steps, because the open form was taken for the request itself (`resources/js/components/takeHome/way.test.ts`)
- [x] Files that aren't as they were approved are named
- [x] The map, the helper and the texts about a delivered change say the same
- [x] Tried by the person it is for, on their own run: from the approval to the merge on GitHub, on 27 December 2026
- [x] A release with V37: [v1.3.0](https://github.com/yousefkadah/tollgate/releases/tag/v1.3.0)

Acceptance tests:

- [x] The change is recognized in several commits, on a branch with another name, and squashed or rebased onto newer code (`crates/tollgate-core/tests/folder.rs`)
- [x] Looking changes nothing, runs none of the repository's programs and doesn't go online (`crates/tollgate-core/tests/folder.rs`)
- [x] The page goes along from the approval to the merge, with commands that work as they are, and still says so once the branch is deleted (`tests/after_approval.rs`)
- [x] With a remote it is pushed and merged on the code host, or merged in the folder and pushed then (`tests/after_approval.rs`)
- [x] A sign-in in the remote's address never shows, and a task can't write a command (`tests/after_approval.rs`)
- [x] Others see how far it is, and no command, folder or error message (`tests/after_approval.rs`)
- [x] A folder that can't be read still gets the first command, and says why (`tests/after_approval.rs`)
- [x] The picture's truck stands at the last step done, on every width (`resources/js/components/takeHome/way.test.ts`)

### V38 While the checks run

- [x] The run's page, the road and the helper say which check runs and about how long is left (0110)
- [x] After a change is handed over, the checks need no terminal
- [x] A Mac stays awake while a run works on it, and its person is told to leave the lid open
- [x] Checks that stand still, or stood still while the computer slept, say so
- [x] Tried by the person it is for, on their own run: 15 minutes of checks, with "about 14 min left" at the start, on 27 December 2026
- [ ] A real run on a Mac that falls asleep or is closed meanwhile
- [x] A release with V38: [v1.3.0](https://github.com/yousefkadah/tollgate/releases/tag/v1.3.0)

Acceptance tests:

- [x] The page says which check runs and how long is left, by what each took before (`tests/while_checks_run.rs`)
- [x] A check that failed shows before the others are done (`tests/while_checks_run.rs`)
- [x] Checks nobody hears from don't look as if they ran, and time asleep is told apart (`tests/while_checks_run.rs`)
- [x] Checks on a worker go by the clock, and say which worker has them (`tests/while_checks_run.rs`)
- [x] A Mac stays awake for exactly as long as the checks take, unless the setting says no (`tests/while_checks_run.rs`)
- [x] The checks go on after the terminal is closed or Ctrl+C is pressed, and one left open says how they went (`tests/while_checks_run.rs`)
- [x] Checks that no program waits for any more end (`tests/while_checks_run.rs`)
- [x] Nothing is guessed that can't be known, and the bar is never full before a check is done (`resources/js/components/checks/words.test.ts`)

### V39 One command to the merge

- [x] `tollgate:take-home` goes from the approval to the merge and asks before each step (0111)
- [x] The terminal of `tollgate:claude` waits for the approval and goes on with it
- [x] The folder goes back to the main branch at the end, and the page says so while it hasn't
- [x] A Mac on battery is told to be plugged in while a run works on it
- [ ] Tried by the person it is for, on their own run
- [x] A release with V39: [v1.4.0](https://github.com/yousefkadah/tollgate/releases/tag/v1.4.0)

Acceptance tests:

- [x] One command takes the change onto its branch, commits, merges and removes the branch, each after a yes (`tests/after_approval.rs`)
- [x] It goes on where it was left, sees a merge on the code host after a fetch, and brings the folder back with what is new there (`tests/after_approval.rs`)
- [x] Where nobody answers it does nothing, at any step (`tests/after_approval.rs`)
- [x] It asks before it takes on files that nobody approved like that (`tests/after_approval.rs`)
- [x] A repository's hook runs without Tollgate's secrets, and can stop it (`tests/after_approval.rs`)
- [x] It waits for the approval, leaves on Ctrl+C, and takes nothing home that was declined (`tests/after_approval.rs`)
- [x] A Mac on battery is told apart from one that charges and one without a battery (`tests/while_checks_run.rs`)
- [x] What the page says about the command and the battery fits where the change is (`resources/js/components/takeHome/way.test.ts`, `resources/js/components/checks/words.test.ts`)

### V40 No surprises after a yes

A trial of the idea behind MiroFish let made-up people try three changes of this repository before their approval. It missed the three faults that people had found later, so it wasn't built. But it found six other things that were wrong, and these are fixed (0112).

- [x] A version of the rules names the projects where it would stop every run, before anyone approves it
- [x] The look in the folder sees the change in files that nobody staged
- [x] Disconnecting a tracker counts the tickets people gave their runs
- [x] The run's page names the people whose approval would still count
- [x] The evidence has the role of everyone who approved
- [x] The healthcare, payments and infrastructure packs know files by their name
- [x] A release with V40: [v1.4.0](https://github.com/yousefkadah/tollgate/releases/tag/v1.4.0)

Acceptance tests:

- [x] A version above no project's class says nothing, one that stops projects names them, and a replay counts their runs (`tests/rules.rs`, `tests/rule_packs.rs`)
- [x] A change in unstaged files is found, committed exactly as approved, and starts none of the repository's programs (`crates/tollgate-core/tests/folder.rs`, `tests/after_approval.rs`)
- [x] A ticket given by hand in the last 90 days counts as a use of its tracker, one that Tollgate took by itself doesn't (`tests/connect_services.rs`)
- [x] The page names everyone whose approval would count and nobody else: not whoever approved, not the requester where the rules say so, not people who don't see the project (`tests/reviews.rs`)
- [x] The evidence tells the chief engineer's approval from an engineer's (`tests/reviews.rs`)
- [x] Each pack refuses such files wherever they are, and leaves words that only look alike (`tests/rule_packs.rs`)

### V41 Before and after

A bug is shown on the old code and on the fixed code before anyone approves the fix (0113). A trial on ten past fixes came first.

- [x] Another Claude Code writes steps that show the bug, from the task and the old code alone
- [x] Tollgate runs the same steps on the old code and on the new, and the core says what they mean together
- [x] The run's page shows both beside each other where a person approves, with what the steps don't check
- [x] The terminal offers it while the checks run, and `tollgate:proof` does it later
- [x] The journal, the evidence and Ask AI know it
- [ ] Tried by the person it is for, on their own run
- [ ] For agents in the sandbox, for workers and marked tickets, and for rules to ask for
- [x] A release with V41: [v1.4.0](https://github.com/yousefkadah/tollgate/releases/tag/v1.4.0)

Acceptance tests:

- [x] Right, the bug shows and can't tell are kept apart, whatever the steps end with or print (`crates/tollgate-core/tests/proof.rs`)
- [x] The steps get a fresh copy each time, no network, a database of their own, and nothing of them stays (`crates/tollgate-core/tests/proof.rs`)
- [x] The writer gets the task and the old code, can only read, and never sees the change or a note about it (`crates/tollgate-core/tests/proof.rs`, `tests/proofs.rs`)
- [x] The page shows what came out before and after, and that the bug is gone or still there (`tests/proofs.rs`)
- [x] A bug that doesn't show gets one more try, and then nothing is said about the change (`tests/proofs.rs`)
- [x] The approval needs the same with a proof and without one (`tests/proofs.rs`)
- [x] The terminal offers it while the checks run, and says what became of it (`tests/proofs.rs`)
- [x] A run that is decided ends its proof, and closing the terminal doesn't (`tests/proofs.rs`)
- [x] Every proof stays, and where two say the opposite the page has both (`tests/proofs.rs`)
- [x] The journal and the signed evidence have it, and only its person gets the command (`tests/proofs.rs`)
- [x] The page says the same in every state, and puts what was tried on both side by side (`resources/js/components/proof/words.test.ts`)

### V42 The network, to look at

Tollgate is stable since 1.0, and what people read first now says so. How the agents, the checks and the person work together is something to play with, not a wall of text.

- [x] The README is short and shows the network at work, and the manual has a place of its own, [GUIDE.md](GUIDE.md), which every download brings along
- [x] A new website with a simulator: one task goes through the network, and everyone in it shows what they get and what they never see
- [x] It also shows what happens when an agent edits a test, when the fix is wrong, and when a line changes after the approval
- [x] The same in Tollgate itself, live, drawn from a person's own runs: every run has a road, with a yard for everyone who works on its task, what each got and gave, and what would happen if something went wrong (0114)
- [x] The website shows that road too, with a made-up task and Tollgate's own code
- [ ] Tried by the person it is for, on their own run
- [x] A release with V42: [v1.4.0](https://github.com/yousefkadah/tollgate/releases/tag/v1.4.0)

Acceptance tests:

- [x] Every command and setting the guide names is there (`tests/promise.rs`)
- [x] Everyone who works on a task, and nobody else, has a place on its road, in the order of the work (`resources/js/components/task/track.test.ts`, `resources/js/components/task/cast.test.ts`)
- [x] A card says what an agent got, may change, handed over and never sees, and claims nothing the run doesn't say (`resources/js/components/task/cast.test.ts`)
- [x] The road is where the run is, and every truck drives the whole way when it plays (`resources/js/components/task/moments.test.ts`)
- [x] What could happen follows the run's own rules, and is never what did happen (`resources/js/components/task/whatif.test.ts`)
- [x] What is left of a run, or of a plan that waits, plays up to the gate (`resources/js/components/task/whatif.test.ts`)
- [x] No name covers another or a button, and the whole road is in view at every size (`resources/js/components/road/labels.test.ts`, `resources/js/components/task/models.test.ts`)
- [x] On a phone the view stays with the trucks, and nothing moves for whoever asked for less motion (`resources/js/components/task/TaskStage.test.ts`)
- [x] The page gets everyone the rules have read a change, in their order, and every list of theirs that limits where an agent may write (`tests/live_map.rs`, `tests/teams.rs`, `tests/test_writer.rs`)
- [x] Nobody is told that a change comes to them who may not approve it (`resources/js/components/task/whatif.test.ts`, `tests/approvals.rs`)
- [x] The website has words for every moment of its task (`resources/js/site/task.test.ts`)

### V43 No terminal needed

The owner asked why they had to open a terminal to have Claude Code work. A press on the run's page starts it now, and the terminal is for whoever wants to talk with it (0115).

- [x] The New run form, the run's road and its page start the person's own Claude Code, which then works by itself
- [x] The page shows what it reads, changes and says, and can stop it and have it go on from there
- [x] It goes on by itself after failed checks, after a change is sent back and after a team's plan is started
- [x] However it ends, the page says why and what to do next. A message does too, unless its person knows already or nothing is left that could send one
- [x] What it says at the end stands above its change, as its own words
- [x] A team's agents keep to the share of the plan their person set, in a terminal too
- [x] Tried on a private copy with the real Claude Code and a real plan
- [ ] The same button for having a change explained, for the security check, the proof and the study of the projects
- [ ] Anthropic's conditions for products that run Claude Code gone through again before a release
- [ ] Tried by the person it is for, on their own run
- [x] A release with V43: [v1.4.0](https://github.com/yousefkadah/tollgate/releases/tag/v1.4.0)

Acceptance tests:

- [x] One press goes from the task to a change that waits for approval, and the program it starts outlives the page (`tests/start_claude.rs`)
- [x] It gets the task, its folder and what reads and edits files, nothing that runs a command, and none of Tollgate's secrets (`tests/start_claude.rs`, `tests/own_computer.rs`)
- [x] Only whoever started the run can press it, only with the one account, and never with an API token (`crates/tollgate-core/tests/own_computer.rs`, `tests/start_claude.rs`)
- [x] One at a time works on a run, whether it was started from the page or in a terminal, after two presses at once, and after its program was killed (`tests/start_claude.rs`)
- [x] None works on once its person stopped it or gave the run up, not even behind a script around it (`tests/start_claude.rs`)
- [x] Stopped, it keeps what it did and said, and goes on from there. It starts over only when asked to (`tests/start_claude.rs`)
- [x] Whoever goes on in a terminal finds what was done, what they added and what it said last, and hands nothing half done over by pressing Enter. One press on the page takes the run back (`tests/start_claude.rs`)
- [x] What the rules refuse is put back before it goes on, and never handed over (`tests/start_claude.rs`)
- [x] It stops at the share of the plan, at the time limit, and with its run (`tests/start_claude.rs`)
- [x] One that is gone without a word is noticed, and can be started again (`tests/start_claude.rs`)
- [x] It goes on after failed checks and after a change is sent back, and is told what failed and all its person added (`tests/start_claude.rs`)
- [x] A team works by itself once its plan is read, and the agents of one step work at the same time (`tests/start_claude.rs`)
- [x] The road leads to a marked ticket's text, and never starts it from beside that (`resources/js/components/map/story.test.ts`)
- [x] A run whose person chose a terminal shows the command first, and so does its next attempt (`tests/start_claude.rs`)
- [x] While it works, the run waits for nobody, on every page (`tests/start_claude.rs`, `resources/js/components/progress.test.ts`)
- [x] Every state has words for its person and for everybody else (`resources/js/components/ownComputer/words.test.ts`, `resources/js/components/map/story.test.ts`)
- [x] An AI's words can't be clicked, hide nothing and lose nothing (`resources/js/components/blocks.test.ts`)

### V44 Connect with one press

The owner asked that nobody has to log in somewhere, make a token and copy it. A press opens the service, the person allows Tollgate there, and comes back connected (0116 to 0122, 0125).

- [x] Jira and Datadog connect with one press and nothing to set up first
- [x] A GitHub Enterprise server, and a company's address at ghe.com, make a private app like github.com does
- [x] PagerDuty connects by allowing it there, once Tollgate is registered there
- [x] The Integrations page says before a press whether it goes straight there, needs something set up once, or takes a token. The token stays, one press further away
- [x] Sentry connects with one press for everyone, since its owner registered Tollgate there (2026-12-28). On a computer of one's own it sends people back, and elsewhere they allow a code
- [x] Linear connects with one press at Tollgate's usual address, and GitLab on any port of one's own computer, since its owner registered Tollgate there (2026-12-29 and 30, 0121)
- [x] Someone in several Sentry organizations, or with several Jira sites, is asked which one Tollgate may use
- [x] Bitbucket and Slack connect with one press on a computer of one's own, by way of a small server that keeps the secrets they insist on (0118). On a server they do with apps of its own
- [x] Everything there is to hear about can be switched on at once. The Notifications page refused more than five of the eight
- [x] Each server sends people back to a page of its own, so none is handed another's answer (0119)
- [x] The small server online, with Tollgate registered at Bitbucket and Slack and its address in `secret_app::SERVER` (2026-12-30, 0122)
- [x] Bitbucket asks again who allowed Tollgate before, and the small server has it do so every time
- [ ] Tollgate registered once by its owner at PagerDuty, with a page of its own (0119), so that one press is enough there for everyone
- [ ] GitLab asked for no more than Tollgate uses, once it lets apps have fine-grained permissions (0121)
- [x] Tollgate's app at Sentry told its own page (2026-12-30), before the first release that has it (0119)
- [ ] Azure DevOps and Teams without anything to set up or paste
- [ ] Figma, if Tollgate should read sketches there: it insists on a secret too, so it would need the small server
- [x] Which Sentry project, PagerDuty service or Datadog tag belongs to a project is pressed on the project's page, which says what is still missing before anything is proposed (0120)
- [x] Linear connected with a real account in one press (2026-12-29), and Bitbucket and Slack (2026-12-30)
- [x] Jira asked as the real Atlassian wants it, after its first try with a real account was refused (2026-12-30, 0125)
- [x] Jira connected with a real account in one press (2026-12-30)
- [x] GitLab connected with a real account in one press (2026-12-30)
- [x] Sentry connected with a real organization in one press (2026-12-31)
- [ ] A run started from a real Jira issue
- [x] The access renewed for real: Linear's after a day, Bitbucket's after two hours (2026-12-30)
- [x] A renewal keeps the new sign-in although its page was closed meanwhile (`tests/connect_services.rs`)
- [ ] GitLab's access renewed for real
- [ ] Each of the others tried with a real account, and a change delivered to a real Bitbucket
- [x] A release with V44: [v1.4.0](https://github.com/yousefkadah/tollgate/releases/tag/v1.4.0)

Acceptance tests:

- [x] One press on Jira ends connected, with its site found and its sign-in renewed for the same server (`tests/connect_with_one_press.rs`)
- [x] One press on Sentry ends connected on a computer of one's own. On a server, with an operator's own app and with a Sentry server of one's own it goes on with a code (`tests/connect_with_one_press.rs`, `tests/connect_services.rs`)
- [x] With several Jira sites or Sentry organizations the person says which after allowing it, and nothing is connected before that. Only the person who was asked can answer, for an hour, and only with a place that was listed (`tests/connect_with_one_press.rs`, `crates/tollgate-core/tests/connect.rs`, `resources/js/components/integrations/Which.test.tsx`)
- [x] The place a person named, or that a stopped connection was for, is taken without asking, and never another one. A connection that works moves only when somebody presses the new place (`tests/connect_with_one_press.rs`, `crates/tollgate-core/tests/connect.rs`)
- [x] What waits for the answer is stored encrypted, and no other page or sign-in takes the question away (`tests/connect_with_one_press.rs`)
- [x] The panel shows what the setup helper filled in before anyone goes to the service (`resources/js/components/integrations/SignIn.test.tsx`)
- [x] A sign-in that leads away from Atlassian is refused, whatever its server says (`tests/connect_with_one_press.rs`, `crates/tollgate-core/tests/connect.rs`)
- [x] Issues are read, found by their label and commented on through Atlassian's server. One that can't be read, or comes without its text, is never taken for an empty one, and one without an author never starts by itself (`tests/connect_with_one_press.rs`, `src/integrations/jira.rs`, `crates/tollgate-core/tests/automatic.rs`)
- [x] Its answers are read as it packs them now and as it did before, and only sites with a Jira are asked about (`tests/connect_with_one_press.rs`)
- [x] Who is about to be sent to Atlassian reads what to do if its page lists no site (`resources/js/components/integrations/Index.test.tsx`)
- [x] A refusal by mistake is asked again for a question, and never for a comment. A server that is down ends no sign-in (`tests/connect_with_one_press.rs`)
- [x] A company that switched the server off is told about the token, and the card of a connection that stopped leads to it (`tests/connect_with_one_press.rs`, `resources/js/components/integrations/Connected.test.tsx`)
- [x] Datadog needs only the site, and keys never go to an address that isn't Datadog's (`tests/connect_with_one_press.rs`)
- [x] PagerDuty says itself which region an account is in (`tests/connect_with_one_press.rs`)
- [x] Only `127.0.0.1` passes an answer on, only to `localhost`, and only the person who asked can use it (`tests/connect_with_one_press.rs`, `tests/server.rs`)
- [x] An answer on any page but that of the server that was asked connects nothing and is sent nowhere, also with the right value. No two servers share a page, and the panel shows the one an app of one's own has to be told (`tests/connect_services.rs`, `crates/tollgate-core/tests/connect.rs`, `resources/js/components/integrations/ways.test.ts`)
- [x] A page that asks for news meanwhile takes away no sign-in, no question and no channel (`tests/connect_with_one_press.rs`, `tests/connect_github.rs`, `tests/connect_slack.rs`)
- [x] An app is made at a company's own GitHub, installed there, and signs in there (`tests/connect_github.rs`)
- [x] No app is made at a GitHub that Tollgate can't reach, and one whose server falls silent afterwards waits, instead of ending on an error page (`tests/connect_github.rs`)
- [x] The same name on two GitHubs is two accounts (`tests/connect_github.rs`)
- [x] An ID that Tollgate comes with is used only where people come back from (`src/integrations/sign_in.rs`)
- [x] Connections by token work as before (`tests/connect_services.rs`, `tests/tickets.rs`, `tests/marked_tickets.rs`)
- [x] A press goes straight there only where nothing has to be chosen or set up (`resources/js/components/integrations/ways.test.ts`)
- [x] One press on Bitbucket ends connected on a computer of one's own, and is renewed the same way. Someone in several workspaces says which, and connects another one beside it (`tests/sign_in_server.rs`)
- [x] A sign-in at Bitbucket carries only the repositories of its workspace, and takes nothing from what a token carried (`tests/sign_in_server.rs`)
- [x] A channel is chosen at Slack, for oneself or to share it, and only who manages channels shares one (`tests/connect_slack.rs`, `resources/js/components/notifications/notifications.test.tsx`)
- [x] Opened anywhere else, both take a token or an address, unless whoever runs the server registered apps of their own (`tests/sign_in_server.rs`, `tests/connect_slack.rs`)
- [x] The small server sends people back only to their own computer, gives an answer only to whoever can prove they asked for it, and stores and logs nothing (`sign-in-server/worker.test.js`)
- [x] A sign-in is renewed only by the app and at the server it was made with. A wrong secret ends none, and a renewal writes nothing over a connection made meanwhile (`tests/sign_in_server.rs`)
- [x] Going to Slack loses nothing that was changed on the page, and removes nothing before Save. A channel hears nothing of a person's own plan unless they switch it on (`tests/connect_slack.rs`, `resources/js/components/notifications/notifications.test.tsx`)
- [x] Every event there is can be chosen for every channel (`tests/notifications.rs`)
- [x] A project hears from the place a person presses in the service's own list, and from nothing it can't read there. Whoever doesn't manage the services can't say it, and each change is recorded (`tests/production_signals.rs`)
- [x] Where the rules ask for something nobody could write, the project's page and the proposal name what is in the way, and no run starts for it. Nothing that could be written is refused (`tests/production_signals.rs`, `tests/improvements.rs`, `crates/tollgate-core/tests/random_inputs.rs`)
- [x] A button that turns something on in the rules goes on from a version that still waits, and opens nothing but tests to a test writer (`tests/production_signals.rs`, `crates/tollgate-core/tests/test_writer.rs`, `resources/js/components/rules/Create.test.tsx`)
- [x] A follow-up asks where the signal came from, also when the project hears from another place by then (`tests/proposal_outcomes.rs`)
- [x] The page shows one next step at a time until proposals come: connect, choose, ask for it in the rules, approve that version. It says when Tollgate last looked and what it couldn't read. The button turns that kind on in the rules, at the usual places or where the rules say tests are (`tests/production_signals.rs`, `resources/js/components/projects/Signals.test.tsx`, `resources/js/components/rules/proposals.test.ts`)
- [x] A service that was just connected asks which project it is for (`resources/js/components/integrations/HeardBy.test.tsx`)

### V45 The harness of each project

The owner asked whether Tollgate can be the harness around their coding agents. Most of it is there, but nobody could see it in one place, or tell what an agent really reads (0123).

- [x] A page draws, for each project, what its agents are told, can use, are kept in with, are checked by and have learned, as a road. A truck drives along it
- [x] It differs by how an agent starts, and says what each one reads at its start. Tried once with the real Claude Code (2026-12-30)
- [x] Instructions that are too long are pointed out, by the measure of the agent's own makers
- [x] A change that touches what later agents are told, may use or start with says so beside its approval
- [x] Claude Code started with the button is told the project's own instructions (0124). A file that is too long stays out, and it is told to search it
- [ ] The same tried with the real Claude Code, on a small task of the owner's
- [ ] A file that an instruction file only names is marked too when a change touches it
- [ ] What Codex and Gemini CLI read, tried with the real ones
- [ ] Better instructions with Tollgate's help: shared ones for several projects, a reason that comes up again told to the next agents. Each as a change that a person approves. A run that shortens a long file is built (V55)
- [ ] Whether a change of the instructions helps, measured on tasks that were done before
- [x] A release with V45: [v1.4.0](https://github.com/yousefkadah/tollgate/releases/tag/v1.4.0)

Acceptance tests:

- [x] The page shows what each agent is given when it starts, also through a file that another one names (`tests/harness.rs`, `crates/tollgate-core/tests/harness.rs`)
- [x] A file that is too long is pointed out, on the project's road and in the list of projects, and only what is committed counts (`tests/harness.rs`)
- [x] Only the ways the rules allow are offered, the one last used first (`tests/harness.rs`, `resources/js/components/harness/Road.test.tsx`)
- [x] Started with the button, Claude Code is handed the project's instructions as they were sealed, whatever an earlier attempt wrote there, and the journal says which (`tests/start_claude.rs`)
- [x] So are the lead and the agents of a team, and one in a terminal is handed nothing (`tests/start_claude.rs`)
- [x] What is too long is only named, and so is what is for a part of the project (`crates/tollgate-core/tests/harness.rs`)
- [x] A project on a code host is read there, and nothing of it stays (`tests/harness.rs`)
- [x] Nobody sees this about a project they may not see, and one that can't be read says why (`tests/harness.rs`)
- [x] A change to agents' instructions or setup is marked beside the approval, and another change isn't (`tests/harness.rs`)
- [x] A file for agents is known in any folder and any letter case (`crates/tollgate-core/tests/harness.rs`)

### V46 A company's own system as a tracker

The owner's team of five developers and three designers keeps its tickets and tasks in a CRM that it built itself. It should work as Jira does (0127).

- [x] A system with a server for AI tools connects by going there and allowing Tollgate, or with a key
- [x] Its open tickets and tasks are listed under **Start a run**, with who has them, when they are due and the last run of each
- [x] The page says what such a system needs, with the address it has to allow
- [x] With a name, an address and a logo in the settings, it stands there under its own name, and one press connects it (0128)
- [x] A system with an API that describes itself (OpenAPI) connects the same way, and is asked only for the permissions to list and read tasks (0129)
- [ ] The name and the logo are given on a page, not in a file
- [ ] Tried with the owner's real one
- [ ] The run's link goes back to the task as a note
- [ ] A marked ticket there starts by itself
- [ ] Pictures in a ticket reach the agent
- [ ] Search on the system's side, for more than the first hundred of each status
- [x] The same list for GitHub, GitLab, Jira and Linear (V54)
- [ ] A sign-in that is on another server than the system
- [ ] A release with V46, with the README and the website saying so

Acceptance tests:

- [x] Only tools that say they only read and whose names say what they list are picked, and nothing they say about themselves counts (`crates/tollgate-core/tests/tracker.rs`)
- [x] A sign-in on another server isn't followed, and a system that doesn't know this Tollgate says what to allow (`crates/tollgate-core/tests/connect.rs`, `tests/own_system.rs`)
- [x] A person connects it and comes back, and the sign-in is renewed as it runs out (`tests/own_system.rs`)
- [x] Only what is still open is listed, also when finished tasks fill the list (`tests/own_system.rs`)
- [x] Someone who may not start runs in the project doesn't see the list (`tests/own_system.rs`)
- [x] A run starts from a task with its text and its checklist, and what it hides is shown and taken out (`tests/own_system.rs`)
- [x] A system with a name connects with one press, at its own address alone, and every message calls it by that name (`tests/own_system.rs`, `resources/js/components/integrations/known.test.tsx`)
- [x] Its logo is sent only to people who are signed in, and runs nothing (`tests/own_system.rs`)
- [x] A task without its text, another task than asked for and a system that is down are said, and start nothing (`tests/own_system.rs`)
- [x] A company connects its API by allowing Tollgate there, and only requests that fetch something are sent, on that server alone (`tests/open_api.rs`)
- [x] What changed last is listed first, also when thousands of old tasks come before it (`tests/open_api.rs`)
- [x] A task's ID can't lead a request to another place (`crates/tollgate-core/tests/tracker.rs`, `tests/open_api.rs`)
- [x] An API that is switched off, or keeps its tasks back, is told apart from one that has none (`tests/open_api.rs`)

### V47 One press works out how a project is checked

The owner couldn't guess what to fill in when adding a project, and asked for an agent that reads the repository and its CI (0130).

- [x] **Let Claude fill this in** on the page that adds a project, for a folder and for a repository on a code host
- [x] What doesn't pass goes back to Claude Code, three answers in all, and one press goes on from there
- [x] The page shows what it reads and which step Tollgate is at, and stops it
- [x] The page about models says that a Claude plan needs nothing there
- [x] The skill knows how a Flutter app is checked, and packages in the project's own folders
- [ ] Tried with the real Claude Code
- [ ] For a team on a server, and with other agents than Claude Code
- [ ] A release with V47

Acceptance tests:

- [x] Claude Code reads a copy of a repository on a code host and can only read, Tollgate tries its answer, and a person adds the result (`tests/preparations.rs`)
- [x] An answer that can't be read and a check that fails go back to it, with what was printed (`tests/preparations.rs`)
- [x] It gives up after three answers, says why, and one press sends it on (`tests/preparations.rs`)
- [x] Its person stops it, nothing of the copy stays, and a second one waits for the first (`tests/preparations.rs`)
- [x] Only someone alone whose rules allow it can start it, and no API token (`tests/preparations.rs`)
- [x] The form leads to what is prepared already, and doesn't guess where it can't know (`tests/preparations.rs`)

### V48 Your own Claude Code can only look

The owner wanted a report about a page before any change to it, with their own Claude Code, and Tollgate refused that (0131). On the way there they had to type a branch that Tollgate knew, and an open page hadn't noticed an update.

- [x] Claude Code on the person's own computer takes runs in analyze mode: it can only read, and what it says last is the report
- [x] The report stands high on the run's page, and the road leads to it
- [x] **Start from** is filled in with the project's branch
- [x] An open page loads itself again after an update, and asks first if something was typed there
- [x] Tried with the real Claude Code
- [ ] A message when a report is ready
- [x] One press makes a task of something a report found (V50)
- [ ] A release with V48

Acceptance tests:

- [x] It gets tools that read and nothing else, its last words are the report, and the page, a terminal and the messages say so (`tests/start_claude.rs`, `tests/own_computer.rs`, `resources/js/components/ownComputer/words.test.ts`)
- [x] A report beside a change is refused, on the page and at the hand-over (`tests/start_claude.rs`, `tests/own_computer.rs`)
- [x] The rules must allow it as for any run on one's own computer (`crates/tollgate-core/tests/own_computer.rs`, `tests/own_computer.rs`)
- [x] The form names the branch of the project that is chosen (`resources/js/components/task/StartRun.test.tsx`)
- [x] A page loads a new version once, never over what someone typed, and never without an end (`resources/js/components/newVersion.test.ts`)

### V49 Nobody waits at Start run

The first real run on a big project stood at its button for 26 seconds and looked stuck (0132).

- [x] The page opens after a few seconds, and the code is fetched beside it
- [x] It says that Claude Code begins by itself once the code is there
- [ ] The code of a project is kept between runs, so that only what is new is fetched
- [ ] A release with V49

Acceptance tests:

- [x] The page answers before the code is there, and Claude Code comes to it by itself (`tests/start_claude.rs`)

### V50 From a report to a run

After the first real report its owner wanted to start a run from it, with their own notes, and the setup list asked them to approve a change that wasn't there (0133).

- [x] A person ticks points in a report, adds notes, and the form of the next run opens with the task written
- [x] The report says which points have a run and how it stands, and the run says where it came from
- [x] The setup list leads from a report to the first change
- [ ] Tried with the real Claude Code, from a report to a merged change
- [ ] A look at the end whether a point is really gone
- [ ] A release with V50

Acceptance tests:

- [x] The points of a report are found, whether it numbers titles, lines in bold or a list, and no line of it gets lost (`src/actions/reports.rs`)
- [x] The form gets what was ticked and nothing else, and only from a finished report of the same project that the person may see (`tests/reports.rs`)
- [x] What hides in a report is shown and stays out of the task (`tests/reports.rs`)
- [x] The link lasts through a change that is sent back and a task that is tried again (`tests/reports.rs`)
- [x] Notes reach the task and never the address (`resources/js/components/report/Report.test.tsx`)
- [x] Nobody is asked to approve a report (`tests/helper.rs`)

### V51 A company's people sign in with Microsoft

The owner of the first company here has Microsoft 365, and wants the team to come in with their work email. It is the first step to one Tollgate that a whole team shares (0134).

- [x] A chief engineer sets it up on a page and tries it before anyone sees the button, and a second person agrees once several work here
- [x] Someone new waits until a person gives them a role, and whoever decides sees them on the dashboard and under People
- [x] A member connects their own account, and their password opens nothing from then on
- [x] It can be turned off without locking anyone in charge out
- [x] A small road shows what happens to a new colleague, to someone with a role and to someone who left
- [ ] Tried with a real company's Microsoft
- [ ] A message when someone new waits
- [ ] One app of ours at Microsoft, so that nobody has to register one
- [ ] Microsoft's clouds for governments and for China
- [ ] A release with V51

Acceptance tests:

- [x] Only an answer of the company's own Microsoft, for this app and this attempt, signs anyone in (`crates/tollgate-core/tests/microsoft.rs`, `tests/microsoft.rs`)
- [x] An answer works once, and only in the browser that asked for it (`tests/microsoft.rs`)
- [x] An address never opens somebody's account (`tests/microsoft.rs`)
- [x] A say takes two, also for someone who came from Microsoft, and a guest is shown as one to both (`tests/microsoft.rs`)
- [x] Nobody among several chooses alone which app at Microsoft lets people in, and the one before stays in use until the next one holds (`crates/tollgate-core/tests/microsoft.rs`, `tests/microsoft.rs`)
- [x] An account that was closed there is out within half a day, and an old password doesn't bring it back (`tests/microsoft.rs`)
- [x] Whoever Microsoft vouches for joins no other organization, and brings no account of another one in (`tests/microsoft.rs`)
- [x] An address that changed hands gets an account of its own (`tests/microsoft.rs`)
- [x] Turning passwords off shuts nobody out who has no other way in (`tests/microsoft.rs`)
- [x] An identity provider in the settings comes first (`tests/microsoft.rs`)

### V52 A company's developers sign in with GitHub

The same owner asked for GitHub beside Microsoft. Developers have an account there anyway (0135).

- [x] A chief engineer names the organization and presses three buttons at GitHub, with nothing to copy
- [x] It stands beside Microsoft or alone, and one can be turned off without the other
- [x] Someone who is new, someone who has an account and someone who left are treated as with Microsoft
- [x] A small road shows what happens to each of them
- [x] After a move to another address, the page says that it takes a new app
- [ ] Tried with a real organization at GitHub
- [ ] A company's own GitHub server
- [ ] A release with V52

Acceptance tests:

- [x] Only an active member of the company's own organization comes in, asked of GitHub at every sign-in (`crates/tollgate-core/tests/github.rs`, `tests/github_sign_in.rs`)
- [x] An answer works once, and only in the browser that asked for it (`tests/github_sign_in.rs`)
- [x] The app sees members and addresses and no code, its key is thrown away, and what GitHub gave for a sign-in is given back (`tests/github_sign_in.rs`)
- [x] Another name at GitHub changes nothing, for a person or for the organization, and whoever takes the old name is somebody else and shuts nobody out (`tests/github_sign_in.rs`)
- [x] Nobody can agree to an app whose asker was removed or has no say anymore (`crates/tollgate-core/tests/vouching.rs`, `tests/github_sign_in.rs`)
- [x] A session ends on time although the service it came through was turned off (`crates/tollgate-core/tests/people.rs`, `tests/github_sign_in.rs`)
- [x] An organization that only asked makes room for another after a day (`crates/tollgate-core/tests/vouching.rs`, `tests/github_sign_in.rs`)
- [x] Nobody among several chooses the app alone (`crates/tollgate-core/tests/vouching.rs`, `tests/github_sign_in.rs`)
- [x] Whoever comes in with one of the two doesn't come in with the other (`crates/tollgate-core/tests/vouching.rs`, `tests/github_sign_in.rs`)

### V53 From a wish to tasks

The owner of a company with four projects asked what is missing between a client's wish and the first run. A person had to take the wish apart by hand (0136).

- [x] Someone writes a wish or takes it from a ticket, adds files, and an agent reads the projects it may touch
- [x] The plan is corrected with presses: answers, tasks to take out, pieces to add, a note
- [x] One yes starts the tasks, each once the ones it builds on are merged
- [x] A road shows the agent at the projects, the plan at its gate and each task on its way
- [x] The page asks for a file the wish speaks of
- [ ] Tried with the owner's real wish, up to the first merged change
- [ ] A release with V53

Acceptance tests:

- [x] A plan names only the projects it was given, has no circles, and keeps two tasks of one project apart (`crates/tollgate-core/tests/wish.rs`)
- [x] The tasks have the person's answers and note in them, and not what they took out (`crates/tollgate-core/tests/wish.rs`)
- [x] One press has the person's own Claude Code read the projects and the files, and it can change nothing (`tests/wishes.rs`)
- [x] On a server the agent the rules name reads them in the sandbox (`tests/wishes.rs`)
- [x] Nothing starts before the yes, and a second yes starts nothing twice (`tests/wishes.rs`)
- [x] A yes to another plan than the one its person read is refused, and an agent that comes back late changes nothing (`tests/wishes.rs`)
- [x] A project only some people see is named in no other's task (`crates/tollgate-core/tests/wish.rs`, `tests/wishes.rs`)
- [x] A task starts once those before it are merged, and not if its person may no longer start runs (`tests/wishes.rs`)
- [x] A plan that fails or is stopped says why, and the plan before it is still there (`tests/wishes.rs`)
- [x] Nobody sees a wish who doesn't see all of its projects, and no API token reaches one (`tests/wishes.rs`)

### V54 A wish starts from a ticket

The owner sent a first wish and asked why it couldn't come from Jira or from their own system. It could, behind a small link and by typing a number (0137).

- [x] The form for a wish begins with where it comes from: one's own words, or a tracker, each with its logo
- [x] A tracker shows its open tickets, and pressing one fills in what it says. So it does where a run starts
- [x] One that isn't connected has its own way to connect it, and the form is there again afterwards
- [x] A ticket can be added to a wish that has a plan, for the agent to plan again with it
- [ ] Tried with a real Jira
- [ ] The tickets of Jira and Linear that everybody may see are chosen on the Integrations page
- [ ] A release with V54

Acceptance tests:

- [x] Every tracker is offered and says whether it is connected (`tests/open_tickets.rs`)
- [x] The open tickets on GitHub, GitLab, Jira and Linear are listed with the run each already has, and nothing is written there (`tests/open_tickets.rs`)
- [x] Only whoever may start runs sees a list. In Jira and Linear they see the places work already comes from, and whoever connects services sees everything (`tests/open_tickets.rs`)
- [x] A ticket that is added to a wish goes to the agent without what it hides, and only as its person saw it (`tests/wishes.rs`)

### V55 Two clearer pages about agents

The owner said that two things have to become clear: what an agent gets, and how several agents work on one task. Both pages showed all there is to know at once. They saw a sketch of each that they could press, and said yes to both (0138).

- [x] The page about what an agent gets answers four questions: what does it read, what can it do, what is closed to it, and who checks it. Each has a tick or a mark
- [x] It says at the top whether the project is ready, and if not, the one thing to fix first
- [x] A button starts a run that shortens an instruction file agents can't take in. Its old text stays in the project, word for word, and the page says so beside Approve
- [x] The road of a run shows who works on the task as figures, and says what each one told the next
- [x] A made-up task plays how a planner, a tester, a coder, a checker and a person share the work, without starting a run
- [ ] The button tried with the real Claude Code, on a file that is too long
- [ ] The road tried on a real run with **A team**
- [ ] A release with V55

Acceptance tests:

- [x] A run that shortens a file may change that file and the one with its old text, and nothing else, whatever else the rules allow (`tests/shortening.rs`, `crates/tollgate-core/tests/shortening.rs`)
- [x] Its agent finds the old text moved, and the file to write is free. That holds on a person's computer, in a sandbox and on a worker (`tests/shortening.rs`)
- [x] It isn't offered, and doesn't start, where the rules close either file, where the file is a link, or for someone who may not start runs (`tests/shortening.rs`, `tests/harness.rs`)
- [x] The run's page says whether the old text is still there word for word, and how long the new one is (`tests/shortening.rs`)
- [x] The four questions have their answers and marks, and the verdict follows from them (`resources/js/components/harness/story.test.ts`)
- [x] The figures, their states and what they told each other are those of the run (`resources/js/components/task/road.test.ts`)

## Open questions

- [ ] One Tollgate for a team whose developers each work with an agent of their own, on Mac, Linux and Windows. Two parts go together. Tollgate on a server hands a run to the Claude Code or Codex on the developer's own computer. And their own tool, such as Claude Code in the Claude app, VS Code or a JetBrains editor, reaches Tollgate through a server for AI tools (MCP) that the repository names: to see tasks, start a run and send a change in to be checked. Such a connection never approves, edits rules or reads secrets.

- [x] Self-hosted first or hosted first? Self-hosted first (DECISIONS.md, 0035).
- [x] DCO sign-off or a CLA for contributions? DCO sign-off (DECISIONS.md, 0046).
- [x] Rules from a policy repository: should a pull request to a separate policy repository propose a rule version, still approved by a second admin in the console? A merged commit drafts a version, which one admin proposes and a second approves in the console; pull requests are never read (DECISIONS.md, 0055).
- [x] Exporting the journal and evidence to a SIEM or object storage, with retention, for compliance teams? Yes: to Splunk, Datadog, Elasticsearch, any signed-JSON endpoint or an S3-compatible bucket, in order, at least once, keyed by hash and locked for the retention period (DECISIONS.md, 0056).
- [x] Challenger routes: should the rules send a share of runs to a second agent or model, to compare them on the scorecards? Yes: a level names a challenger and a share, each change draws from its first run and the rule fingerprint, every level must allow the challenger, and the scorecards only report (DECISIONS.md, 0057).
