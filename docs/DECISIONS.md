# Decisions

Short records of choices that shape the code. Add a new entry rather than editing an old one; mark superseded entries.

## 0001 Laravel Rust for the control plane

**Decided:** December 2026.

The control plane needs auth, a database, queues, durable workflows and a web UI. Laravel Rust provides all of them in one Rust codebase, and durable workflows map directly onto the run lifecycle, with `wait_for` handling human approval.

**Trade-off:** Laravel Rust is a 0.x public beta that needs Rust 1.99, so its APIs may change. To limit the impact, every trust decision lives in `tollgate-core`, which doesn't depend on the framework.

## 0002 A dependency-free trust core

**Decided:** December 2026.

`crates/tollgate-core` has no third-party crates. Scope rules, manifests, candidate hashes and the journal decide whether an agent's change is trusted, so they must stay small enough for one person to audit. Supply-chain attacks on developer tools were a recurring problem in 2026.

**Trade-off:** SHA-256 is implemented in the crate and checked against the NIST test vectors. Replacing it with RustCrypto's `sha2` is a tracked follow-up (PLAN.md, M1); the public API stays the same.

## 0003 Run existing agents; don't build one

**Decided:** December 2026.

Tollgate competes on governance and verification, not on agent quality. V1 runs Claude Code, Codex CLI and Gemini CLI through their headless modes, plus any agent that speaks the Agent Client Protocol.

## 0004 Apache-2.0 for everything

**Decided:** December 2026.

Everything one company needs to govern agents safely is open source: rules console, RBAC, SSO, audit trail, sandbox drivers, verification, evidence export and V1 connectors. Apache-2.0 is the easiest license for enterprise legal teams to approve, and it includes a patent grant. Revenue, if any, comes from hosting, fleet features and support, not from closing governance features.

## 0005 Rules can only tighten, and fail closed

**Decided:** December 2026.

Org, team and repo rules combine so that a lower level can add protections but never remove them. If no level grants writable paths, nothing is writable. `.git/**` and `.tollgate/**` are always protected.

## 0006 Seal from Git objects, not `git archive`

**Decided:** December 2026. Changes the approach in PLAN.md, M2.

The seal is written from `git ls-tree` and `git cat-file`, so it is the commit's tree byte for byte. `git archive` applies the archived tree's own `.gitattributes`: `export-ignore` can drop files (a commit could hide its tests from the seal) and `export-subst` rewrites contents. The repository must not decide what gets sealed.

Git runs with the caller's `GIT_*` variables removed, replace objects and fsmonitor off, and only read-only plumbing, so no hook, filter or helper runs. Paths must be clean UTF-8 with no `.git` segment in any case, and unusual file modes are refused. Submodules are left out and stay as they are (0087). Named uncommitted paths must be files, may not pass through a symlink, and may not be under `.git` or `.tollgate`.

**Trade-off:** a few more lines than piping `git archive` into `tar`, and no dependence on how the host's `tar` treats symlinks and absolute paths.

## 0007 Docker sandbox defaults

**Decided:** December 2026.

- **User:** the agent runs as the owner of its work tree, so it can write where the rules allow. The driver refuses a work tree owned by root, so agents never run as root.
- **Secrets:** values reach the container through the Docker client's own environment, named with `--env NAME`, so they never appear on a command line or in process lists. Secret names the client itself reads (`DOCKER_*`, `HOME`, `PATH`, proxy and TLS variables) are refused. The client otherwise starts with an empty environment apart from `PATH`, `HOME` and `DOCKER_*`.
- **Protected paths:** each protected directory is bind-mounted read-only as a whole, and each protected file outside one. Symlinks are never mounted, because Docker would mount their host targets. Protected files the agent creates later can't be pre-mounted; the scope check catches those.
- **Mount syntax:** `--mount` values are CSV, so every field is quoted. A path containing a comma can't add mount options.
- **Also always on:** `--init`, `--log-driver none` (agent output stays off the daemon's disk), no swap, `noexec` on `/tmp`, and `docker rm --force` after every run, so no work tree stays mounted after a kill.
- **Tests:** they use `busybox` pinned by digest. Without Docker they skip, so contributors can run the suite anywhere; CI sets `TOLLGATE_REQUIRE_DOCKER=1` so a missing Docker fails the build instead.

## 0008 Exact patches and fail-closed verification

**Decided:** December 2026.

- **The patch comes from manifests.** Tollgate copies the seal into a throwaway repository, overlays exactly the changes the scope check passed, and runs `git diff --binary`. It refuses if the work tree changed after inspection, or if any change is a symlink or touches `.git` in any letter case.
- **The throwaway repository ignores the code's own Git settings.** Its git directory sits outside the tree. It has no system or global config, no hooks, and no excludes. Attributes are read from the empty tree (`--attr-source`, which needs Git 2.40+), so a repository's `.gitattributes` can't convert line endings or mark text as binary. `git add --force` keeps files `.gitignore` would hide. Applying a patch happens outside any repository.
- **A patch carries the tree hash it must produce.** Applying it anywhere fails unless the result has exactly that hash.
- **Verification fails closed.** It refuses to run with no required checks. Each check runs in a new sandbox with no network on a fresh copy of the seal with the patch applied. A candidate can be built only from a report that passed, ran in an isolated sandbox, and covers the exact seal, patch and resulting tree. The local driver can't produce an approvable change.
- **Checks combine like scope rules.** Lower levels can add checks but not remove them. Two levels that give the same check name different commands are refused rather than resolved. The candidate's rule fingerprint covers both scope rules and checks.

## 0009 Who can do what in the control plane

**Decided:** December 2026.

- **Roles are per organization.** Chief engineers propose rules and manage integrations. Chief engineers and rule approvers approve rule versions. Chief engineers and engineers start runs and approve changes. Viewers and auditors only read. People outside an organization get 404, not 403, for its runs and rules.
- **API tokens are for machines.** A token has the `runs:submit` scope, the `runs:read` scope or both, and nothing else exists to grant. Tokens are shown once and stored as SHA-256 hashes. Every browser route refuses any request that carries an `Authorization` header, so a token can't reach an approval, a rule or an integration even if a route is added carelessly later.
- **A rule version needs two people.** The proposer can't approve their own version: the policy refuses it, and a database check constraint refuses it again. Versions are never edited. Each carries the fingerprint of its document, and a run refuses any version whose document no longer matches.
- **The requester can't approve their own change** unless some rule level allows it and none forbids it.
- **Every run has its own hash-chained journal.** Each append verifies the stored chain first, so an edited or deleted event stops the run from recording anything else. `tollgate:verify-journal` checks every run and exits 1 on a broken chain.
- **Integration tokens are encrypted at rest** (`Encrypted<String>`) and never serialized: pages and the API only say whether one is stored.

## 0010 One durable workflow per run, bound to one candidate

**Decided:** December 2026.

- **Each stage is a workflow step:** seal, agent, inspect, verify, candidate, then a wait for approval, then deliver. Blocking core work runs in `task::spawn_blocking`. The agent step runs at most once, so a retry never re-runs, or re-bills, an agent.
- **Approval is bound to the candidate twice.** The workflow waits on a token that names the candidate hash, so an approval can only resume the run waiting for that exact change. The approve handler rebuilds the candidate from the stored seal, patch, report and rules before granting it, and delivery rebuilds it again and checks the grant. A mismatch blocks the run instead of delivering.
- **Run files are temporary.** Sealed sources and work trees live under `TOLLGATE_WORK_DIR` and are removed when a run ends. Removal retries for about a second, because Docker Desktop briefly refuses to unlink a bind-mount point right after a container exits.
- **Until M5, only local repositories run,** and delivery writes the exact approved patch to `deliveries/<run>.patch`.

## 0011 Delivery through the code host's API, checked by blob ID

**Decided:** December 2026.

- **Tollgate never pushes Git history the agent produced.** It applies the approved patch to a fresh copy of the seal and writes those files through the host's API as one new commit on `tollgate/run-<id>`, whose parent is the sealed base commit.
- **The host's answer is checked before anyone can see the branch.** Tollgate computes the Git blob ID of every approved file. On GitHub it checks each stored blob, then compares the new commit with its base: the changed paths must be exactly the approved ones, deletions exactly where approved, and every blob ID equal. Only then does it create the branch and open a draft pull request. GitLab creates the branch with the commit, so a commit that fails the check is deleted. A failed delivery fails the run; it is not retried, so a half-finished delivery never repeats.
- **The host's own rules stay the final gate.** Tollgate opens drafts, sets a `tollgate` commit status, and shows code owners (from the CODEOWNERS file in the sealed base) and branch rules on the approval page. It never merges.
- **Fetching uses one shallow fetch of one commit** into a bare repository inside the run directory, removed after sealing. The token goes to Git as an `http.extraHeader` through environment configuration, never on the command line or in a URL. Git runs with no system or global config, no credential helpers, no hooks and no prompts, and only the protocols in `TOLLGATE_GIT_PROTOCOLS` (HTTPS by default).
- **A GitHub App stores its private key as the integration secret.** For each use Tollgate signs a JWT valid for nine minutes and exchanges it for an installation token. RS256 signing comes from `aws-lc-rs`, which the app already depended on through `rustls`. The trust core still has no dependencies.
- **Errors from code hosts report the status code, never the body,** because bodies can echo request data.

## 0012 Tickets: what the agent reads and what the human sees

**Decided:** December 2026.

- **Hidden text is removed and shown.** `tollgate_core::ticket::inspect` strips HTML comments, Markdown comment lines, Unicode tag characters (decoded so the human can read them) and invisible characters. The agent reads only the visible text. The person starting the run sees each hidden part and must confirm they read it.
- **What was previewed is what runs.** The start page carries a digest of the ticket. Starting the run fetches the ticket again and refuses if it changed.
- **Machines can't vouch for tickets.** The API accepts a ticket reference, but refuses any ticket or text with hidden parts, since no person has looked at it.
- **Only members start runs.** No webhook, issue label or comment starts a run. The ticket's author is shown and journaled, but grants nothing.
- **Trackers are told, not trusted.** Tollgate comments the run link on the ticket when the run starts and when it is delivered. A tracker that is down never fails a run; the journal records the miss.

## 0013 Single sign-on through OpenID Connect

**Decided:** December 2026.

- **One identity provider per deployment, for one organization,** configured through environment variables. OpenID Connect only. SAML is not built.
- **Roles come from groups at every sign-in.** `TOLLGATE_SSO_ROLES` maps groups to roles, most privileged first. Someone removed from a group loses the role at their next sign-in. Someone in no mapped group loses their membership and can't sign in.
- **Linking is narrow.** A new identity links to an existing account by email only if the provider says the address is verified, the account is not already linked to another identity, and the account belongs to no other organization. An identity provider decides which addresses it calls verified, so it must not be able to sign in to accounts outside the organization it speaks for.

## 0014 Model traffic goes through Tollgate, and runs hold budget

**Decided:** December 2026.

- **The gateway is part of the control plane,** at `/api/gateway`, not a separate proxy. An agent gets a token for its run alone: random, stored only as a hash, accepted only while the run's agent runs, and revoked when the run settles. Provider keys never enter a sandbox. A route names where its key is read from (`env:NAME`); keys are never stored in the database.
- **Egress is closed by a network, not by trust.** Each Docker run gets its own internal network. Its only other member is a relay container (BusyBox `tcpsvd` and `nc`, pinned by digest, no capabilities, read-only) that pipes TCP to Tollgate's gateway port and can reach nothing else. The agent has no DNS outside the network and no route out. The local sandbox has no egress control and is reported as not isolated.
- **The gateway forwards narrowly.** Only `POST` to the route's model endpoints (Anthropic: `/v1/messages` and `/v1/messages/count_tokens`; OpenAI: `/v1/chat/completions` and `/v1/responses`), and only for the route's model. Every request is logged, forwarded or refused.
- **Responses are read whole before they are returned,** so a dropped connection can't skip the accounting. The cost is latency: an agent sees a streamed answer arrive all at once.
- **Routing is the core's decision.** The cheapest route the rules allow wins, priced on a fixed estimate (`TOLLGATE_ROUTE_ESTIMATE_*`); every other route records why it was passed over.
- **Budgets are monthly per organization, in UTC.** A run holds its rules' per-run budget, or `TOLLGATE_RUN_RESERVATION_CENTS`, through one conditional `UPDATE`, and database checks refuse negative amounts. A run settles once, when its agent stops or the run ends, whichever is first: it is charged what the gateway metered, or its whole hold if any usage is unknown, including a call still in flight or an answer that was lost.
- **Known limit:** the gateway checks spend before each call, not during one, so a run can spend past its hold by what its calls in flight cost when it crossed the line. Settlement records that true spend.

## 0015 Evidence is an in-toto statement in a DSSE envelope

**Decided:** December 2026.

- **Format:** an in-toto Statement v1 in a DSSE envelope, signed with Ed25519. The plan named JFrog's Agentic Process Evidence and the TODO Group's AI-BOM. Neither published a predicate type for agent work that we could find, and JFrog Evidence takes any in-toto statement with a custom predicate type. So the envelope and statement follow the standards and the predicate is Tollgate's own, documented in `docs/EVIDENCE.md` and only ever extended within v1.
- **The subject is the patch's bytes,** by plain SHA-256, so anyone can check the delivered patch file without Tollgate. On a code host the delivered commit is a second subject.
- **The core defines what is signed and what must match.** DSSE's pre-authentication encoding and the comparison of a statement's claims with the run's record live in `tollgate-core`. The app builds the JSON and signs with aws-lc-rs, because the core has no dependencies and so no cryptography beyond SHA-256.
- **The statement and the journal point at each other:** the statement names the journal event it was issued after, and the next event records the statement's digest.
- **One key per deployment,** from `TOLLGATE_EVIDENCE_KEY`. It is never stored or printed after `tollgate:evidence-key` makes it. Its public half is served openly. Without a key, statements are still issued, unsigned, and the run page says so: a delivered change is never held back for want of evidence.

## 0016 Telemetry follows the GenAI conventions; metrics name what they can't measure

**Decided:** December 2026.

- **Spans:** `invoke_agent {agent}` for an agent's run, with the tokens it used; `chat {model}` for each call the gateway forwards; `execute_tool {check}` for each verification check, which Tollgate runs itself (`gen_ai.tool.type` `function`). What an agent does inside its sandbox is invisible to Tollgate and is not traced.
- **Version:** the conventions are still in development (`semantic-conventions-genai` v0.1.0). Every span carries `tollgate.semconv.schema_url`, so a consumer knows which version it reads.
- **Agents can't choose trace IDs:** the application no longer continues `traceparent` headers from incoming requests, because the gateway's callers are agents.
- **Metrics come from Tollgate's own records only.** Time to merge, escaped defects, gate accuracy and bypasses need data from code hosts or incident tools. The metrics page lists them as not measured rather than showing a number that means something else.
- **Who sees metrics:** chief engineers, rule approvers and auditors, since metrics name reviewers and show spend.

## 0017 Fuzzing stays outside the trust core's dependencies

**Decided:** December 2026.

- **Two layers.** `crates/tollgate-core/tests/random_inputs.rs` generates hostile paths, patterns and file trees with a small seeded generator and checks invariants, not examples. It has no dependencies and runs on stable with every test run. `TOLLGATE_FUZZ_SEED` and `TOLLGATE_FUZZ_ITERATIONS` replay or widen it.
- **Coverage-guided targets** for `normalize_path`, `Pattern` and `Manifest::scan` live in `crates/tollgate-core/fuzz`, a crate of its own with its own workspace. It depends on `libfuzzer-sys` and `arbitrary`; `tollgate-core` itself still has none. CI runs each target for ten minutes nightly and one minute on pull requests that touch the core.
- **Names the scanner could misread are refused, not guessed at:** a file name with a backslash fails the scan, and both layers check that it does.

## 0018 SQLite for trying Tollgate out; Postgres for production

**Decided:** December 2026.

- **Both drivers are built in,** chosen by the `DATABASE_URL` scheme. The schema builder, the one raw condition in budgets and every test work on both, and CI runs the whole application suite on each.
- **`.env.example` defaults to SQLite and the `sync` queue,** so the quickstart needs one binary, Docker and Git. Production should use Postgres and a queue worker: SQLite takes one writer at a time.
- **With the `sync` queue, no page waits for a run it starts.** That queue runs a workflow right where it is started. A page's request ends when the page is closed, and its run stopped there, still marked as at work. So a run started from a page, the API or a timer goes on beside the request, and what a person decides about a change is carried to its end whether or not they stay. A command still waits for its run. A run that goes on inside `serve` is lost if `serve` is killed, which a queue worker avoids.
- **The quickstart is a command, `tollgate:quickstart`,** not a separate demo build. It refuses to run in production, because it creates people with a known password.
- **The work directory is always absolute.** A release binary's storage path is relative to where it runs, and the sandbox only mounts absolute paths. The quickstart found this.

## 0019 Rule packs are rule sets of their own

**Decided:** December 2026.

- Adding a pack proposes it as a new organization rule set, under the usual rule: nothing changes until a second admin approves it.
- Rule sets only add restrictions, so a pack can never loosen an organization's rules or drop its checks. Merging a pack into an existing document would have needed a merge that a reviewer must trust.
- Packs set protected paths, a file limit, a data class ceiling and no self-approval. None adds checks, since a pack can't know a repository's test command.
- Packs ship in the binary from `resources/rule-packs/`, and a test adds and approves each one.

## 0020 Releases carry signed build provenance

**Decided:** December 2026.

- A version tag builds Linux (x86-64 and Arm) and macOS (Arm) archives, then attests their SLSA build provenance with `actions/attest`, signed through Sigstore, and opens a draft release. A maintainer publishes the draft: no release goes out unreviewed.
- Actions in the release workflow are pinned to commits, and the build jobs have read-only permissions. Only the final job can write releases and attestations.
- Users check a download with `gh attestation verify`, as `SECURITY.md` describes.

## 0021 Agent adapters: fixed command lines, the task on stdin, the sandbox as the boundary

**Decided:** December 2026.

- **Command lines are fixed.** A headless CLI gets its flags and, if one was routed, a model name that must look like one. The task goes on standard input. Ticket text is written by whoever filed the ticket (THREAT-MODEL.md, T1); on the command line it could pass the CLI a flag, run into Linux's 128 KiB limit on one argument and show in process lists. Claude Code and Gemini CLI read piped input as context for a prompt, so they get a fixed prompt that points at it; Codex reads its whole prompt from stdin when the prompt argument is `-`.
- **The CLIs' own prompts and sandboxes are off.** Claude Code runs with `--permission-mode bypassPermissions`, Codex with `--sandbox danger-full-access`, Gemini CLI with `--approval-mode yolo --skip-trust`, and the ACP client grants each permission request once. Nobody is there to answer a prompt, each vendor documents these settings for runs inside a container, and Codex's own sandbox needs kernel features the hardened container drops. The boundary is Tollgate's sandbox, the scope check and verification, none of which depend on the agent cooperating. Trusting the workspace means the CLIs read the repository's own config (`.claude/`, `.gemini/`, `AGENTS.md`), which is untrusted, but only inside the sandbox.
- **One key per agent.** Each CLI gets its documented key variable (`ANTHROPIC_API_KEY`, `CODEX_API_KEY`, `GEMINI_API_KEY`) through `agent::give_key`, which refuses a second secret. `HOME` is `/tmp`, so CLI state goes away with the run.
- **A small ACP subset.** Protocol version 1: `initialize`, `session/new` with no MCP servers, and one `session/prompt`, whose agent message chunks are the result. The client offers no file system or terminal and answers those methods with "method not found", because they would run on the host, outside the sandbox. It reads strictly: a line that isn't JSON-RPC 2.0, another protocol version, an error answer or a stop reason other than `end_turn` fails the run. Lines are capped at 4 MiB, nesting at 128 levels, and duplicate keys are refused.
- **Ending a conversation.** Closing the agent's stdin ends it, as the ACP transport describes. An agent still running 5 seconds later is stopped and reported as `Exit::Stopped`, so a stuck agent can't hold a sandbox until its timeout.
- **Usage** is normalized to input tokens (cached included), cached input tokens and output tokens (reasoning included). For Claude Code the per-model `modelUsage` counts, which include subagents, win over `usage`, which covers only the main loop. Missing or unreadable usage is unknown, never zero, so a budget charges the full reservation (M6). ACP reports no billed tokens.

Sources, checked December 2026, and also cited in `crates/tollgate-core/src/agent/`:

- Claude Code: [headless](https://code.claude.com/docs/en/headless), [CLI reference](https://code.claude.com/docs/en/cli-reference), [permission modes](https://code.claude.com/docs/en/permission-modes), [environment variables](https://code.claude.com/docs/en/env-vars), and the result message in the [Agent SDK reference](https://code.claude.com/docs/en/agent-sdk/typescript).
- Codex CLI: [non-interactive mode](https://learn.chatgpt.com/docs/non-interactive-mode), [CLI commands](https://learn.chatgpt.com/docs/developer-commands?surface=cli) and [approvals and security](https://learn.chatgpt.com/codex/agent-approvals-security) (moved from developers.openai.com/codex); the JSONL events in [`exec_events.rs`](https://github.com/openai/codex/blob/main/codex-rs/exec/src/exec_events.rs) and stdin handling in [`cli.rs`](https://github.com/openai/codex/blob/main/codex-rs/exec/src/cli.rs).
- Gemini CLI: [headless](https://geminicli.com/docs/cli/headless/), [CLI reference](https://geminicli.com/docs/cli/cli-reference/), [trusted folders](https://geminicli.com/docs/cli/trusted-folders/), [authentication](https://geminicli.com/docs/get-started/authentication/); the JSON fields in [`output/types.ts`](https://github.com/google-gemini/gemini-cli/blob/main/packages/core/src/output/types.ts) and [`uiTelemetry.ts`](https://github.com/google-gemini/gemini-cli/blob/main/packages/core/src/telemetry/uiTelemetry.ts). The docs say unpaid and Google One users moved to Antigravity CLI in June 2026; API-key use, which Tollgate needs, still goes through Gemini CLI.
- ACP: [overview](https://agentclientprotocol.com/protocol/overview), [transports](https://agentclientprotocol.com/protocol/transports), [initialization](https://agentclientprotocol.com/protocol/initialization), [session setup](https://agentclientprotocol.com/protocol/session-setup), [prompt turn](https://agentclientprotocol.com/protocol/prompt-turn), [tool calls](https://agentclientprotocol.com/protocol/tool-calls).

**Trade-off:** the flags rest on documentation and on fake CLIs in the tests until pinned agent images and a stub model endpoint exist (PLAN.md, M2 follow-ups). When a CLI release renames a flag or an output field, runs fail with an error instead of passing silently.

## 0022 Which agent a run uses, and what it holds

**Decided:** December 2026.

- **A run names its agent.** `command` runs the project's command with the ticket in `TOLLGATE_TICKET`, as before. `claude-code` and `codex` run those CLIs headless with the ticket on standard input (0021). `acp` runs the project's command as an Agent Client Protocol agent, with the ticket as its one prompt. Any other name is refused before anything is recorded, and the rules' `agents` list still decides which of these a team may use.
- **The project's command starts a CLI.** If it is set, it replaces the CLI's program name, so an image can install the CLI under another path or behind a wrapper. The image must contain the CLI; Tollgate doesn't install it.
- **A CLI calls only its vendor's models.** Routing gets the agent's provider (`routing::Need::provider`), so Claude Code is offered only Anthropic routes and Codex only OpenAI routes. A route to another provider is passed over with that reason. A CLI with no route at all is refused before budget is reserved, because without one it would have no model.
- **The agent's one key is the run's gateway token.** A CLI gets it in the variable it reads (`ANTHROPIC_API_KEY`, `CODEX_API_KEY`) through `agent::give_key`, which refuses a second secret; an ACP agent gets it in its provider's usual variable. Each CLI finds the gateway through its own documented setting (`Cli::point_at`): `ANTHROPIC_BASE_URL` for Claude Code, and `-c openai_base_url="…/v1"` for Codex, whose documented key is a config key rather than a variable. *Codex's setting is superseded by 0027: a model provider of Tollgate's own.* `command` agents keep both of M6's variables.
- **Gemini CLI waits.** The core adapter is ready, but the gateway doesn't serve Google's API: the model is in the path, the key in `x-goog-api-key`, usage in `usageMetadata`. Gemini CLI also refuses a plain-HTTP base URL unless it is a loopback address, and the sandbox reaches the gateway by name. A `gemini` run is refused with that reason until both are solved. *Superseded by 0026: the loopback rule came from Gemini CLI's documentation, but its code had already dropped it.*
- **What the agent says is kept as little as possible.** The journal still keeps only hashes of the agent's output. An adapter's answer becomes an analyze run's findings, and its error becomes the run's failure, cut to 500 characters. Both have the run's token removed first, although by then it no longer works. The agent's own token counts are ignored, because the gateway meters every call.
- **Evidence names the command that ran.** The journal records the agent's command line when it finishes, and the evidence statement takes it from there, so a CLI's flags and model are part of what was signed.

**Trade-off:** the flags and settings still rest on documentation and fake CLIs (0021). An image whose CLI version renamed one fails the run with the CLI's error rather than passing silently.

## 0023 Paths on macOS and Windows checkouts

**Decided:** December 2026.

Sandboxes use case-sensitive Linux file systems, but the repositories Tollgate delivers to are checked out on macOS and Windows, which by default treat `Tests/add.rs`, `tests./add.rs` and `tests/add.rs::$DATA` as `tests/add.rs`.

- **Protected patterns match the way those systems compare names.** `glob::fold_path` ignores letter case, cuts an NTFS stream name and drops trailing dots and spaces in each segment. `Pattern::matches_any_case` matches a path as written or folded, and the effective scope uses it for protected patterns only. Writable patterns stay exact, so neither change can make more writable. The rules fingerprint doesn't change, because the rules didn't: the same fingerprint now means a stricter check.
- **A new path may not name the same file as another.** `scope::same_names` reports `Violation::SameName` for an added path, or one of its directories, that folds to the same name as a different path in the changed tree, such as `readme.MD` beside `README.md` or `Docs/new.md` beside `docs/`. Changed and deleted paths add no clash, so a case-only rename passes and clashes already in the repository don't block other work. `scope::inspect` runs it alongside the rules.
- **Folding leans toward joining names.** Each character is upper-cased and then lower-cased, which joins more than case folding does (`ı` with `i`), never fewer that we know of.

**Not covered:** Unicode normalization (macOS treats the two spellings of `é` as one name; we don't) and Windows 8.3 short names (`GITHUB~1` can name `.github` when short names are on). Protected patterns written in ASCII aren't affected by the first, because the only characters whose canonical form is ASCII are the Kelvin sign, which lower-cases to `k`, and the two punctuation marks `fold_path` maps itself. The second needs a reviewer to question `~1` names, as THREAT-MODEL.md, T8, says.

**Trade-off:** a repository may legitimately hold names that differ only in case. A run can still change them, but it can't add another.

## 0024 The core keeps its own SHA-256 and its own random tests

**Decided:** December 2026.

- **SHA-256 stays in `hash`.** It is checked against the NIST vectors and the million-`a` vector, and on 256 MiB of data it gave the same digest as OpenSSL. It runs at about 200 MiB/s on an M1 Max, where OpenSSL's hardware-accelerated SHA-256 reached about 1.7 GiB/s. A run hashes the tree twice, at seal and at the scope check, so a 100 MiB repository costs about a second, against runs that take minutes. RustCrypto `sha2` would be faster, but it is a dependency, and the core's rule is that everything it trusts is code we can read in one place. The hardware instructions need `unsafe`, which the core forbids. SHA-256 has no data-dependent branches or table lookups, so our implementation has no timing leak to fix. Revisit this if sealing a large repository becomes slow; every digest goes through `Sha256`, so the swap would be local to `hash`.
- **Property tests use the core's seeded generator, not `proptest`.** `tests/random_inputs.rs` already had a reproducible xorshift generator for normalization, patterns and the scanner. It now also checks that the scope check says what the rules say, written out independently, in any order of changes; that a further level only tightens; that protection ignores letter case; and that checking only new paths keeps a clash-free tree clash-free. Breaking the every-level writable rule, case-insensitive protection or the directory clash check makes one of them fail. `TOLLGATE_FUZZ_SEED` and `TOLLGATE_FUZZ_ITERATIONS` replay or widen a run. This keeps the core free of dev-dependencies too.

**Trade-off:** we give up `proptest`'s shrinking, so a failure reports its seed and inputs unshrunk.

## 0025 The gateway forwards only tools the agent runs itself

**Decided:** December 2026.

The gateway forwarded request bodies as they were, so an agent could ask its provider to reach the internet on its behalf: Anthropic's `web_search` and `web_fetch` server tools and remote MCP servers (`mcp_servers`), OpenAI's `web_search` and `mcp` tools, Google's `googleSearch` and `urlContext`. A fetch of a URL the agent writes is a way out of the sandbox that closed egress doesn't see (THREAT-MODEL.md, T3). Codex made it concrete: it declares live web search in every request when its sandbox is `danger-full-access`, as Tollgate runs it.

- **The trust core decides what is forwarded.** `tollgate_core::gateway::check` takes the API, method, path, query, body and the run's model, and returns the call to make or why not. The endpoint and model rules that were in the app's gateway moved there too, as AGENTS.md asks of trust decisions. The body is read with the core's strict JSON reader, which refuses duplicate keys, so the app can't forward a body that the check read differently.
- **Tools are allowed by kind.** Allowed: Anthropic tools with no type or `custom`, and its client-run `bash_`, `text_editor_`, `computer_` and `memory_` tools; OpenAI's `function`, `custom`, `local_shell`, `shell`, `apply_patch` and `computer_use_preview`; Google's `functionDeclarations`. Everything else is refused with its kind named, so a provider tool added later is refused until it is reviewed. Code execution is refused too: it needs no egress, but it runs at the provider, where Tollgate can't see it.
- **Query strings aren't forwarded,** except Google's `alt=sse` on a streamed call. A key in a query is dropped.
- **Codex runs with web search disabled** (`-c web_search="disabled"`); otherwise every Codex call would be refused. Claude Code and Gemini CLI declare provider-side search only in a separate call, when the model asks to search, so only that call fails and the agent carries on without the web.

**Trade-off:** agents lose provider-side web search and fetching. They had no web in the sandbox either; a team that wants it needs a reviewed, logged path of its own, not one hidden in model calls.

## 0026 Gemini CLI through the gateway

**Decided:** December 2026.

- **The gateway speaks Google's Gemini API.** Routes may name the provider `google` (base URL `https://generativelanguage.googleapis.com`). The gateway accepts the run's token in `x-goog-api-key`, forwards `POST /v1beta/models/{model}:generateContent`, `:streamGenerateContent` and `:countTokens` (and the same under `/v1`), sends the route's key in `x-goog-api-key`, and meters `usageMetadata`: prompt and tool-use prompt tokens as input, candidate and thinking tokens as output. A stream is a series of events with running totals, or a JSON array of chunks, and the largest totals count. Counting tokens is free.
- **Every Google call goes to the run's model.** Gemini CLI uses helper models of its own for small tasks (summaries, loop checks, routing). Its model configuration names them, with no one setting that changes them all, and Google's API names the model in the path. So the gateway writes the run's model into the path, whatever model the call named, rather than refusing the helpers and breaking the CLI. The run still reaches only its routed model, at the route's prices and data class. Anthropic and OpenAI calls must still name the run's model, because Claude Code and Codex can be told to use it everywhere.
- **A Google route's model must be a plain model ID** (letters, digits, `-`, `.` and `_`, starting with a letter or digit), because it is written into a path. Saving a route checks it, and the gateway checks it again.
- **Plain HTTP is fine for Gemini CLI.** Decision 0022 followed Gemini CLI's documentation, which says a custom base URL must use HTTPS unless it points at a loopback address. The check was removed from the code in April 2026 (Gemini CLI pull request 26234, "Allow non-https proxy urls to support container environments"), so the sandbox reaches the gateway by name, as Claude Code and Codex do. What it sends is the run's token, not a provider key.
- **A Gemini run holds one key,** the run's token in `GEMINI_API_KEY`, and finds the gateway through `GOOGLE_GEMINI_BASE_URL`.

**Trade-off:** a helper call meant for a small model is billed at the run's model's prices. The calls are small, and they are metered and held to the run's budget like any other.

## 0027 Pinned agent images, tested with the real CLIs

**Decided:** December 2026.

- **Tollgate ships an image per CLI** in `images/`: `node:24-bookworm-slim` pinned by digest, the CLI's version pinned in `package.json`, and every package pinned by integrity hash in `package-lock.json`. Each image installs its CLI under `/opt` and turns off the CLI's auto-updates and telemetry. Projects run an image by digest (`images/build.sh` prints one), or build their own `FROM` it with their toolchain, since checks run in the same image. Releases publish some of them (0029).
- **The real CLIs are tested through the real gateway.** `tests/agent_images.rs` runs each CLI in its image under the sandbox, serves the gateway port with the application's own gateway handler, and stubs only the model upstream. The stub asks for one shell command and then answers in each API's streaming format. The test passes when every call was forwarded and metered, the provider got the route's key and never the run's token, and the fix is the run's patch. CI runs these tests when the images, the adapters, the sandbox or the gateway change, and on `main`.
- **Codex runs get a model provider of Tollgate's own.** Codex's built-in OpenAI provider opens a WebSocket to `/responses` before falling back to HTTPS, and its configuration can't turn that off (`supports_websockets`, `codex-rs/model-provider-info`). The gateway answers only `POST`, so every run waited out five refused retries. Instead, `-c` flags define a `tollgate` provider with the gateway as its base URL and `CODEX_API_KEY` as its key. A custom provider sends ordinary HTTP requests by default.
- **The gateway looks inside OpenAI namespaces.** Codex 0.179 groups its own functions into tools of type `namespace`, and the gateway refused every Codex call as a provider-side tool. A namespace is now judged by the tools it holds, at any depth, so one that hides web search is still refused.
- **The Gemini image chooses its auth type.** Gemini CLI 0.74 picks a `gateway` auth type whenever `GOOGLE_GEMINI_BASE_URL` is set. Its headless mode then stops with "Invalid auth method selected", because its own check doesn't know that type; this is unfixed on Gemini CLI's main branch as of December 2026. The `gemini-api-key` type reads the same base URL, so the image sets `security.auth.selectedType` to it in `/etc/gemini-cli/settings.json`. System settings override the repository's own. Tollgate can't write files into the sandbox, so another image needs the same setting.

**Trade-off:** each CLI's version is fixed until someone updates its folder, and the tests cover one tool call in each CLI's own format. A version that changes its wire format or its settings fails these tests first. A model's real behaviour, and calls that only some prompts trigger, such as compaction or web search, are not covered.

## 0028 ACP agents are asked for the routed model

**Decided:** December 2026.

- **The client picks the routed model where the agent offers it.** ACP schema 1.39 made session config options stable: `session/new` may answer with `configOptions`, and the client sets one with `session/set_config_option`. After `session/new`, Tollgate looks for the first `select` option in the `model` category whose values, flat or grouped, include the route's model ID exactly. If that option's current value is another model, Tollgate sets it before the prompt. If the agent refuses, the run fails as for any refused request.
- **Nothing more is guessed.** The spec says categories are for display and must not be needed for correctness. So when an agent offers no such option, or names its models differently, Tollgate leaves the agent's own choice alone. The agent still gets the route's model in its provider's usual variable, and the gateway still refuses calls to any other model.
- **Usage waits.** Billed token counts are in ACP only as the unstable `cumulativeUsage`. Tollgate keeps to the stable schema, and the gateway meters every call.

**Trade-off:** an agent whose model values aren't the provider's model IDs, such as `opus` or `default`, isn't switched. If its default is another model, the gateway refuses its calls, as before.

## 0029 Releases publish the agent images they tested

**Decided:** December 2026.

- **What is published:** a version tag builds every agent image on x86-64 and on Arm, each on a runner of its own architecture. It then runs `tests/agent_images.rs` against those images. It pushes the very images it tested, so what users pull is what ran the real CLI through the gateway.
- **How it's published:** a later job joins each image's two architectures into one multi-architecture image on `ghcr.io/yousefkadah/tollgate`. The image is tagged with the CLI's version and the release's tag. The job attests its SLSA build provenance with `actions/attest`, as for the binaries, and the draft release lists each image's digest.
- **Claude Code is built, not published.** Codex CLI and Gemini CLI are Apache-2.0. Claude Code's package points to Anthropic's own terms, not an open-source license, so Tollgate doesn't redistribute it. Its image is still built and tested in every release, and users build it with `images/build.sh`.
- **Arm is tested on every change.** The Agent images workflow runs on both architectures, so a change that breaks one fails before a release.
- **The images carry no BuildKit provenance.** With its provenance record a local image is an index of two manifests, and Docker pushes each manifest to the tag in turn. The first release run showed GitHub's registry refusing the second of those writes, which left a tag pointing at the provenance record instead of the image. `images/build.sh` builds with `--provenance=false`, so each image is one manifest pushed in one write. The published image's provenance is the GitHub attestation, as for the binaries.

**Trade-off:** a release takes longer, because it builds Tollgate twice more to test the images, and leaves a tag per architecture in the registry beside each multi-architecture image. A new package on GitHub's registry may start private. The maintainer checks each package's visibility before publishing the draft release.

## 0030 Checks run on the maintainer's machine

**Decided:** December 2026.

- **GitHub's CI, Fuzz and Agent images workflows are turned off.** They are disabled in the repository's settings, and their files stay. A pull request merges once the full local gate passes: formatting, clippy with warnings as errors, the core's rustdoc, the test suite on Postgres and SQLite with Docker, and the frontend checks (AGENTS.md, Commands).
- **What still runs on GitHub:** the Release workflow, which tests the agent images on both architectures before it pushes them, the Pages deployment and Dependabot.
- **What no longer runs on every change:** x86-64 Linux, the nightly fuzzing and the agent image tests, which need the images built locally first. Earlier entries that say CI runs these describe the same workflows. `gh workflow enable` turns each one back on.

**Trade-off:** a change can break x86-64 Linux, Arm or the agent images unnoticed until a release runs those tests, so a release fails where a pull request would have.

## 0031 Tollgate asks the code host what became of each delivery

**Decided:** December 2026.

- **A scheduled check, not webhooks.** Every fifteen minutes, `tollgate:check-merges` asks GitHub or GitLab about each delivered pull or merge request that is still open, using the organization's existing integration. Requests delivered more than 90 days ago are no longer asked about. Webhooks would add an endpoint that takes input from outside, and a secret per integration to check it. Asking needs neither, and a few minutes' delay matters little to a metric.
- **What it records.** When the host says a request merged or closed, the run stores the time and the request's head commit, and its journal gets `delivery.merged` or `delivery.closed`. The metrics page shows the median time from delivery to merge, and how many requests were merged or closed unmerged.
- **Merges with other commits are flagged.** Tollgate delivers a draft, and people can push to its branch before merging. A merge whose head isn't the delivered commit carries changes no one approved in Tollgate. The journal records `as_delivered: false`, the run page shows a warning, and the metrics page counts these merges. Tollgate reports this after the fact. The code host's branch protection is what can prevent it.
- **Failures wait for the next check.** A host that can't answer leaves the run as it was, and the check names the run without the token. Nothing is added to the journal, so a host that is down doesn't fill a run's journal with misses.

**Trade-off:** time to merge lags by up to fifteen minutes. A deployment that doesn't run the scheduler never measures it. A head reported by a compromised host would be believed, as any host answer is.

## 0032 gVisor and Kata run as Docker runtimes, and rules can require them

**Decided:** December 2026.

- **Runtimes of the Docker driver, not new drivers.** Docker starts a container under gVisor (`runsc`) or Kata Containers when given `--runtime`. The hardened defaults, the egress network and the gateway relay stay as they are, so `TOLLGATE_SANDBOX=gvisor` or `kata` changes only which kernel the agent talks to. `TOLLGATE_SANDBOX_RUNTIME` names the runtime when Docker knows it by a name other than `runsc` or `io.containerd.kata.v2`. A name that isn't a plain word is refused, so it can't add flags.
- **No fallback.** Docker refuses a runtime it doesn't have, and the run fails with status 125. Tollgate never retries under runc.
- **The agent finds the gateway through its hosts file.** Docker's DNS on a network works through firewall rules in the container's network namespace, which gVisor's own network stack never sees. So `tollgate-gateway` didn't resolve under gVisor. The relay's address now goes into the agent's `/etc/hosts` with `--add-host`, under every runtime.
- **The relay stays on runc.** It runs only Tollgate's own pinned BusyBox image and forwards bytes to one address. No agent code runs in it.
- **Rules name the sandboxes they accept.** Any level can say `"sandboxes": ["gvisor", "kata"]`. Levels combine by intersection, like agents and models, so a lower level can only narrow the list. `local` can't be named, because it isn't isolated. An empty list adds no restriction and is left out of the document, so rule versions written before the field existed keep their fingerprints.
- **Checked wherever code runs.** The sandbox is checked when a run is submitted, before the agent starts and before the checks run, because a queue worker may be set up differently from the server that accepted the run. Rebuilding the candidate checks the sandbox named in the verification report too, so a change verified elsewhere can never be approved or delivered.
- **Reports name the runtime.** The journal and the verification report say `gvisor` or `kata` instead of `docker`, so evidence shows which one ran the agent and the checks.

- **Tested under gVisor on Linux.** `TOLLGATE_TEST_RUNTIME=gvisor` moves every core Docker test onto gVisor. All 157 core tests passed under it in a throwaway Docker daemon with gVisor installed: the lockdown, read-only protected paths, the egress relay, verification, and the CLI and ACP agents. On Docker Desktop for Mac they must run inside Linux, because shared folders report every file as owned by root, and gVisor enforces that where runc doesn't.

**Trade-off:** gVisor and Kata start more slowly, and gVisor doesn't implement every system call, so some agents or checks may not run under it. Installing them is up to whoever runs Tollgate. Kata needs hardware virtualization, which Docker Desktop on Apple silicon doesn't offer, so it is still untested.

## 0033 Azure DevOps delivers through pushes and checks each file

**Decided:** December 2026.

- **One push creates the branch and its commit.** Azure DevOps's push API takes the files and a ref update together, so there is no step where the files exist without a branch, as on GitHub. Naming the base commit as the branch's old object puts the new commit on it, as the reference's "new branch" sample does. A commit that fails the check is deleted again by updating the branch to forty zeros, as on GitLab, and no pull request opens.
- **The check reads three things.** The commit must have exactly one parent, the approved base. Its list of changes, folders left out, must name exactly the approved paths, with deletions where approved. Each delivered file's Git object ID, read back at that commit, must equal the approved bytes' blob ID. The changes list doesn't carry object IDs, so each file is read separately.
- **No executable files.** The push API has no way to set a file's mode, and the file lookup doesn't show one, so Tollgate couldn't check the mode it delivered. A change that adds, edits, makes or unmakes an executable file is refused before anything is sent. Deleting one is fine.
- **What a project names.** A project is `project/repository`, and the integration's address is the organization's, such as `https://dev.azure.com/contoso`. Names may have spaces. The token is a personal access token, sent as Basic credentials with an empty user name, to the API and to Git. Every call names API version 7.1.
- **Branch policies, read by type ID.** The reviewer sees the minimum approval count, whether required reviewers apply (Azure's nearest thing to code owners), and every other blocking policy, such as a build, as a required check. Policies are matched by their fixed type IDs, because the API's display names differ from the web UI's. Azure Repos has no CODEOWNERS file, so none is read.
- **Merges.** The scheduled check reads `completed` as merged and `abandoned` as closed, at the pull request's closing time, and compares the last merged source commit with the delivered one (0031).
- **Not a ticket source yet.** Azure Boards work items are a separate API. A run on an Azure DevOps project starts from a typed task or a ticket from another integration.

**Trade-off:** a change to a script can't be delivered to Azure DevOps at all. Tollgate's commit status on Azure DevOps is a pull request check only if a branch policy asks for it. Deleting a failed branch can itself fail, which leaves a branch with no pull request. The pull request description is cut at 4,000 characters, a limit Azure DevOps is known to enforce though its reference doesn't state it. Tested against a faked API built from Microsoft's reference, not yet against a live organization.

## 0034 Bitbucket Cloud delivers through one upload and reads each file back

**Decided:** December 2026.

- **Bitbucket Cloud only.** Bitbucket Data Center has another API, so an integration with any address but `https://bitbucket.org` is refused. A project is `workspace/repository`. The token is an access token or an API token, both sent as a bearer token to the API and with the user name `x-token-auth` to Git, as Atlassian's guides say.
- **One upload creates the branch and its commit.** The `/src` endpoint takes the files as a multipart form with the branch and the parent, and puts the commit directly on that parent. Each file field is named by its path from the root, with a leading slash so no file is read as one of the form's own fields. Deletions go in `files`. A path with a quote, a backslash or a control character can't be named exactly in a form field, so it is refused before anything is sent. A commit that fails the check is deleted again, and no pull request opens.
- **The branch name has no slash.** It is `tollgate-run-{id}` on Bitbucket. Its branch endpoints take the name in the URL path, and the reference doesn't say how a slash there is read.
- **The check reads the commit back.** The upload's answer names no commit, so Tollgate reads it from the new branch. It must have exactly one parent, the approved base. Its diffstat, without rename detection, must name exactly the approved paths, with deletions where approved. Bitbucket reports no blob IDs, so each delivered file is read back at that commit and hashed. Each file's mode must be what was approved. An executable file is uploaded with `x-attributes="executable"`, the diffstat must call it executable, and a link, LFS or submodule entry fails the check.
- **Branch restrictions.** The reviewer sees the approval count, passing builds, and every other `require_*` restriction whose pattern covers the branch, as a required check. Restrictions set by branch type, from Bitbucket's branching model, aren't mapped to branches, and the reviewer is told how many there are. Bitbucket reads `.bitbucket/CODEOWNERS` to suggest reviewers, and Tollgate shows its owners.
- **Merges.** The scheduled check reads `MERGED` as merged and `DECLINED` or `SUPERSEDED` as closed, at the pull request's `closed_on` time. A pull request may give its commit by short hash, so the check asks the host for the full one before comparing it with the delivered commit (0031).
- **Not a ticket source.** Bitbucket's own issue tracker isn't supported.

**Trade-off:** reading every delivered file back costs one request per file. The reference describes `x-attributes` in two spellings and file attributes as both a string and a list. Tollgate sends the standard parameter form and reads both forms, and a host that stores another mode fails the check. Tested against a faked API built from Atlassian's OpenAPI description, not yet against a live workspace.

## 0035 Workers are self-hosted first, and trees travel to them as bundles

**Decided:** December 2026.

- **Self-hosted first.** The first workers run on machines the organization that runs Tollgate controls: the control plane's own host, or private machines it registers. A hosted service, where Tollgate runs the workers for others, waits until self-hosted workers have run in practice. It needs answers this doesn't, such as who holds the model keys and how one customer's runs are kept from another's.
- **A worker gets only the source and gives back only files.** Sealing, the scope check, the candidate, approval and delivery stay on the control plane with every secret. A worker receives the sealed tree, runs the agent or the checks, and returns what changed. The control plane never takes a worker's word for what the change is: it rebuilds the work tree from its own seal and runs the same scope check it runs today.
- **Trees travel as bundles.** A bundle lists paths with their new bytes and execute bit, a symlink's target, or a deletion, and names the tree hash the result must have. It comes from a manifest diff, so it carries exactly what a manifest sees. The patch format can't carry this, because a patch refuses symlinks, and an agent may make them for the scope check to judge.
- **Reading a bundle trusts nothing in it.** The encoding is lengths and bytes, with no escaping. Paths must be normalized, unique and in order. A bundle that ends early, runs long, names more entries than it holds or has an unknown kind is refused. It is written only into a fresh copy of the seal, never through a symlink the seal has or the bundle makes. It can't delete a path that isn't there or replace a directory that still holds files. If the result isn't the tree it promised, the copy is removed. A fuzz target and a randomized test throw altered bundles at it.

**Trade-off:** a bundle holds whole files, not differences, so a change to a large file sends all of it. Bundles are read into memory, so the control plane must limit their size before reading one.

## 0036 Self-hosted workers pull jobs and are checked on return

**Decided:** December 2026.

- **One setting moves execution.** `TOLLGATE_EXECUTION=local` keeps running agents and checks on the control plane's machine, as before. `workers` hands both to registered workers and runs neither on the control plane. A run keeps the choice it started with. Any other value is refused rather than read as either.
- **Workers are registered from the console.** `tollgate:add-worker` registers a machine for one organization with a name, a location (local, private or cloud) and the most sensitive data class it may see, and prints its token once. Only its hash is kept. `tollgate:remove-worker` takes it away. Registration is done on the control plane's console, like API tokens; there is no page for it yet.
- **Workers pull.** A worker runs `tollgate:worker`, which asks the control plane for a job over HTTPS (or plain HTTP to its own machine) with its token and the sandbox it runs. Nothing connects to a worker, so it can sit behind a firewall. A job that goes wrong is logged and the worker asks again; it stops when the control plane no longer knows its token. Worker tokens work only on the worker routes, and a person's API token isn't one.
- **Who may take a job.** A worker is handed a job only for its own organization, for code no more sensitive than its limit, in a sandbox the run's rules accept, and never the checks of a run whose agent it ran. The location is recorded with every job it takes, so a run's journal says where its code went.
- **What a worker gets.** For the agent: the sealed tree as a bundle, the agent and its command, the ticket, the read-only paths, the time limit and the run's gateway token, opened when the job is handed out. For the checks: the sealed tree, the patch and the required checks. Never an integration token, a model key or the database.
- **What comes back.** The agent's changes, as a bundle against the seal, with how the agent ended. The control plane rebuilds the work tree from its own seal and the bundle, and runs the same scope check as for a local run. The checks' report counts only if it answers exactly the run's required checks, in the project's image, for the exact seal and patch, in the sandbox the worker claimed. Every report is checked this way now, wherever it was made.
- **Time limits.** A job must be finished within `TOLLGATE_WORKER_WAIT_SECONDS` (one hour by default) plus the time the agent or checks may run, plus a minute. Otherwise the job expires, the run stops and its gateway token stops working. A late answer is refused. The run waits on a token it claims when it starts, so a worker that answers before the run is waiting isn't lost.
- **The gateway stays on the control plane.** An agent on a worker reaches the model through the worker's relay, which forwards to the control plane's gateway at `TOLLGATE_GATEWAY_HOST` and `TOLLGATE_GATEWAY_PORT`. Its token stops working as soon as the worker answers.

**Trade-off:** the worker that runs the checks is trusted to run them honestly: Tollgate can check what a report is for, not that its commands ran. Keeping the checks off the agent's worker means a deployment needs two workers to verify anything. The relay speaks plain HTTP to the gateway port, so workers must reach it over a private network or a tunnel. A whole seal travels to the worker in one response and is held in memory, and a removed worker's jobs stop their runs only when their time is up.

## 0037 E2B runs agents and checks in hosted microVMs, only where rules name it

**Decided:** December 2026.

- **The driver is in the trust core; HTTP is not.** `E2bSandbox` decides what a sandbox may reach, what runs as root and what as the agent, how much comes back and when a run has gone on too long. The core has no HTTP client, so the application hands it a `Transport` over its own. The wire format follows E2B's published API: `POST /v2/sandboxes` and `DELETE /sandboxes/{id}` on the control plane, and envd's `/files` and its Connect stream `process.Process/Start` in the sandbox.
- **One sandbox per run, killed however it ends.** It is made from the template registered for the run's image, lives at most the run's timeout plus 20 minutes, and is killed as soon as the run is over, failed or not.
- **Templates are trusted by configuration.** E2B runs templates, not images, so `TOLLGATE_E2B_TEMPLATES` maps each pinned image to the template built from it. Tollgate can't check what a template holds: the operator must build each one from the exact digest.
- **The network is addresses, not names.** Without a gateway, the sandbox has no internet access and all outbound traffic is denied. With one, it may reach only the gateway's IPv4 addresses, resolved when the run starts, and finds the gateway by a line in its hosts file. E2B's domain rules aren't used, because allowing any domain also lets the sandbox reach Google's DNS server on every port. The sandbox's ports are closed to the public. The gateway is the control plane's public HTTPS address (`TOLLGATE_E2B_GATEWAY_URL`), where the run's token is checked as for any run.
- **Trees travel as tar.** envd moves files, not trees, so the work tree goes up as a tar archive and comes back as one, which the agent controls. The core reads it strictly (`Bundle::from_tar`): clean relative paths, each once, none through a file or symlink, no special files, hard links only to files already read, exactly one archive with nothing after it, and 1 GiB at most. It is unpacked beside the work tree and replaces it only whole. Checks don't send their tree back (`RunSpec::discard_changes`). Images need `sh` and `tar`.
- **Read-only paths are root's.** Setup runs as root. It makes the agent's user (`tollgate` unless `TOLLGATE_E2B_USER` names another) if the template lacks it and gives it the tree. Each read-only path becomes root's and unwritable. Each directory above one becomes root's with the sticky bit and open to all, as `/tmp` is, so the agent can add and remove its own files there but not move root's. Setup follows no link in the tree. A check run as the agent's user then refuses the run if that user is root or can use `sudo` or `doas` without a password, as E2B's own `user` can.
- **Rules must name it.** A run in E2B hands the code, the ticket and the run's gateway token to another company's machines. Rules that name no sandboxes accept Docker's runtimes but not E2B. A level that names `e2b` accepts it, and a narrower level can drop it again. This is checked when a run is submitted, before the agent, before the checks and for every report.
- **Not yet:** conversations, which ACP agents need, so `acp` can't run in E2B; gateways reached over IPv6.

**Trade-off:** E2B is trusted to run the template asked for and to hold the network rules it was given; Tollgate can't see inside. The gateway's addresses are resolved once per run, so a gateway that moves mid-run is lost. A read-only path holds only while the agent can't become root some way the check doesn't try, such as a setuid program in the template; the scope check, which runs regardless, still refuses a change to one. A returned tree is held in memory. The driver is tested against a scripted E2B and a Docker-backed stand-in that speaks its API; the test against the real E2B runs only when `TOLLGATE_TEST_E2B_TEMPLATE` and `TOLLGATE_E2B_API_KEY` are set.

## 0038 Review rules say who must approve, and the trust core scores every change

**Decided:** December 2026.

- **Rules say how many people and who.** A level's `review` names how many people must approve every change (`approvals`), more for changes to some paths or one from a role (`require`), which paths are sensitive, and what a high-risk change needs (`high_risk`). Every level's requirements apply together, so a team or repository can ask for more but never less. With no review rules a change needs one approval, as before. A rule may ask for 1 to 10 approvals, and only for a role that approves changes (chief engineer or engineer). A chief engineer's approval counts as an engineer's too.
- **The score is explainable and comes only from the verified change.** `Review::assess` in the trust core scores a change from what it touches, as model `tollgate.risk.v1`: files changed, deleted, sensitive, dependency manifests and lock files, build, CI and deploy files, deleted or changed tests, files made executable, the patch's size, and whether the rules require any checks. Every point belongs to a factor with its reason and the paths behind it, each factor has a cap, and the same change always scores the same. Nothing the agent says counts. The stored change list must be exactly the difference between the seal and the tree the patch was verified to make, or the run can't be approved; sizes come from the patch, because a stored entry's size isn't covered by any hash.
- **A threshold, not a verdict.** The score never approves or refuses anything alone. A level's `high_risk` adds its requirement once the score reaches its threshold (50, the start of the high band, unless it names one). Bands are low below 20, medium below 50 and high from 50.
- **Approvals count once per person, as roles stand now.** Each person may approve a candidate once, and the database holds one approval per person per candidate. A role requirement counts only people with the role. Someone who has left the organization, no longer approves changes, or started the run when the rules say they may not approve it counts toward nothing.
- **Counted at approval and again at delivery.** Each approval is recorded, then the approvals are counted. The run waits until they meet every requirement; the approval that completes them moves the run on and resumes it, once. Partial approvals are journalled as `approval.recorded` with what is still needed; `approved` still means the run's approvals are complete. Delivery rebuilds the candidate and the assessment, checks every counted approval against the candidate, and blocks the run unless they still meet the rules.
- **Not in the candidate hash.** The review rules come from the run's rule versions, which can't change once proposed, and are worked out again from them at approval and at delivery, so they are left out of the rules fingerprint. Rule versions without review rules keep their fingerprints.
- **Shown before anyone approves, and in the evidence.** The run page shows the score, every factor and the requirements, with how many approvals count toward each. The signed statement lists every counted approver and the score and requirements delivery checked.

**Trade-off:** the weights are a first guess, not measured; post-merge audits (V3) will calibrate them, and changing them means a new model name. Pattern-based factors can be dodged by naming: a build script under an unusual name isn't seen as one, which is why the rules' sensitive paths and path requirements exist. A path requirement is met by approvals of the whole change, not a review of those paths alone. Roles are read at approval and at delivery, so demoting someone between the two blocks the run rather than delivering it.

## 0039 AI reviewers are inputs to the review gate, never approvers

**Decided:** December 2026.

- **Rules name the reviewers.** A level's `review.reviewers` lists AI reviewers by name, each one of Tollgate's agents (`claude-code`, `codex`, `gemini`, `acp` or `command`), in the project's image or one pinned by digest, with a command where the agent needs one. Each has a rule: a finding at its severity (`on`, high unless it names one) brings on its requirement (`approvals`, from `role` if it names one). A reviewer is an agent on the code, so the rules must allow its agent, and its model route is chosen as a run's is, for its data class and allowed models. Names are unique across levels and the rules may ask for at most five reviewers. Rules that name none keep their fingerprints.
- **A reviewer reads the verified change, in a sandbox, after the checks.** Once the checks pass, and before the candidate is proposed, each reviewer runs on a fresh copy of the seal with the verified patch applied, which must give the patch's tree. It is told the ticket, given the patch, or the changed paths if the patch is over 200 KiB, and asked for one JSON object of findings. Nothing it writes is kept. It has its own gateway token and its own budget reservation, apart from the agent's, both settled when it ends; what it spent counts toward the month's budget and the metrics, and the run's own cost stays the agent's. With workers, the reviewers are one job, which never goes to the worker that ran the agent.
- **The trust core reads the answer, strictly.** `review::Verdict::read` takes the last object in the answer whose first member is `findings`, with prose or a code fence around it, and nothing after it but a fence. A verdict holds at most 50 findings, each with a severity of low, medium, high or critical, a message of at most 1000 characters, and optionally a clean repository path and a line. Any other member, an answer over 256 KiB, or anything else out of format is no verdict, with the reason. The answer is kept as it came and read again whenever approvals are counted.
- **Findings and failures can only add.** Each finding adds points (2, 5, 15 or 30 by severity, at most 40 from one reviewer) to the risk score, with its reason and paths, so findings count toward a level's high-risk threshold too. A finding at a rule's severity adds that rule's requirement. A reviewer that didn't run, failed, ran past its time or answered out of format gives no verdict, which adds 15 points and its rule's requirement: silencing a reviewer never gets a change through more easily. Nothing a reviewer says can approve a change, remove a point or loosen a requirement.
- **The candidate binds the verdicts.** Where the rules ask for reviewers, the candidate hash (`tollgate.candidate.v2`) also covers a digest of every reviewer's verdict, in rule order, so an approval is for the findings it was shown. A verdict rewritten or deleted after it was read changes the candidate, and the run can't be approved or delivered. A verdict for another tree than the verified patch's is refused outright. Candidates without reviewers hash as before (`v1`).
- **Shown before anyone approves, and in the evidence.** The run page lists each reviewer's findings, or why it gave no verdict. The journal records each verdict's hash and the hash of the answer, and the signed statement lists every reviewer's findings and the verdicts' digest.

**Trade-off:** a reviewer is only as good as its model, and a change can carry text aimed at it; it can then miss a problem, but never wave one through, because it has no way to lower anything. A worker could likewise claim a reviewer found nothing, which is why the reviewers never run on the agent's worker; the same is true of a compromised reviewer, and is the reason its findings are inputs rather than a gate. A reviewer that fails or wanders from the format makes a change need more approvals, which costs people time rather than safety. The severity points are a first guess, like the rest of the score, until post-merge audits calibrate them.

## 0040 Post-merge audits read the merged branch, and only report

**Decided:** December 2026.

- **Two weeks after the merge, once.** Every day, `tollgate:audit-deliveries` audits each delivered change the code host merged at least 14 days ago and no more than 90 days ago, if it hasn't been audited yet. It fetches the tip of the project's default branch, which the pull or merge request targeted, shallowly into a throwaway bare repository, using the organization's existing integration, as sealing fetches a commit. A host that can't be read leaves the change for the next day, and nothing is journaled.
- **The trust core reads the approved patch against that commit.** `audit::Audit::of` asks Git, file by file, whether the approved patch could still be taken back out of the branch's tree (the file is kept), could be applied to it again (the change to it was undone), or neither (it was changed again). It reads the commit into an index of its own and never a work tree, with no hooks, system or global config, or attributes from the code. A change is kept when every file is, reverted when every file is undone, and reworked otherwise. Git matches a hunk's lines and the three lines around them, so edits elsewhere in a file don't count, but any edit to a file the change added does.
- **The approved patch, not what merged.** The audit follows the change people approved in Tollgate. A request merged with other commits (0031) is audited the same way: whatever those commits changed in the approved files counts as changed again.
- **What is recorded.** The run stores the fate, each file's fate, the branch, the commit read and how many days after the merge it was read, and its journal gets `delivery.audited` with the paths not kept. The run page says what became of the change.
- **Calibration is a report, and people act on it.** The metrics page sets the audits made in its window against the band each change was scored in when its candidate was proposed and against each risk factor it had, and lists the most recent changes not kept, with their paths. When low-risk changes were reworked or reverted at least as often as high-risk ones, with at least 10 audited changes in each band, it says the score isn't telling them apart and links to the rule sets. Audits never change a rule, a weight or a score themselves. A chief engineer acts on them by proposing a rule version (sensitive paths, path requirements, reviewers, the high-risk threshold), which goes through rule approval like any other.

**Trade-off:** reworked is not the same as wrong. A file changed again two weeks later may have been improved, or touched for something unrelated next to the change, so the report compares bands rather than judging single changes, and each one links to its run for a person to read. A change kept for two weeks can still have caused an incident: audits see code, not outages or bug reports, which the metrics page still lists as not measured. A tip reported by a compromised host would be believed, as any host answer is (0031); it can only skew a report that changes nothing on its own. The risk model's weights stay fixed until enough audits show how to change them, and changing them means a new model name.

## 0041 Production signals propose improvements, and a person starts each one

**Decided:** December 2026.

- **Rules opt in.** A level's `improvements.tests` names the paths a test proposal may write. Until a project's rules name some, Tollgate reads nothing from production for it and proposes nothing. Rule versions without `improvements` keep their fingerprints.
- **Tollgate asks; nothing is pushed to it.** Every hour, `tollgate:collect-signals` reads, with the organization's Sentry token, the issues each project's Sentry project (`tollgate:project --sentry-project`, or `tollgate:signals`) resolved that were seen in the last 14 days. It needs only read access, and there is no webhook, so no new endpoint faces the internet and a control plane behind a firewall works. Each Sentry issue becomes at most one proposal, and a check makes at most 10 per project; the rest wait for the next. A Sentry that can't be read is reported and asked again next time.
- **The trust core writes what the agent reads.** `improvement::draft` builds the task from fixed instructions and a few fields: the error's type and message, where it happened, how often and when, and at most 20 of the application's own stack frames, each as file, line and function. Local variables, source lines, request data, tags, users and breadcrumbs are never read. Each field is put on one line and capped, so a message can't fake the task's structure, and hidden text is removed and reported, as for a ticket (0012). The draft's digest is stored with the proposal.
- **A person starts it.** The proposal page shows the exact text, anything hidden in it, and the paths the proposal may change. Starting needs a browser session, a role that starts runs, the digest of the text the person read, and their word on any hidden part. A proposal starts once; anyone who may start runs can dismiss it instead. API tokens can't start proposals.
- **The same gate, on a narrower scope.** The run is a build run under the rules in force, with the Sentry issue as its ticket. On top of every level's writable paths, each level's `improvements.tests` is another writable layer, so the run may change only paths every level gives tests, and protected paths stay protected. The narrowed scope is part of the rules fingerprint the candidate binds. Verification, the review gate, approvals and delivery are unchanged.

**Trade-off:** an error message can carry text an attacker chose, such as a request crafted to fail with instructions in it. The person reading the proposal, the hidden-text check, the narrowed scope and the gate are the defenses, but the agent still reads the message. Messages can also hold personal data: the run's data class and model rules apply as for any run, but Tollgate doesn't classify signal text, so the person starting the run decides. A project whose rules protect its test paths gets no test proposal through, on purpose: the narrowing never unprotects anything. Polling hourly means a proposal can arrive up to an hour after the fix.


## 0042 Rules are written in a form, and the document stays the record

A box of JSON made the rules console hard to use for anyone who doesn't know the document's fields by heart.

- **The form edits the same document.** Proposing a version shows each part of the rules as a section of a form: where agents may work, the checks, approvals, agents and models, the budget and proposals from production. The form builds the same rule document as before and sends it the same way, so fingerprints, validation in the trust core and the second admin's approval are unchanged. A field the form doesn't show is kept as written.
- **A level can say nothing.** Where a level may leave a setting to the others, such as writable paths, a file limit, a budget or whether the requester may approve, "not set here" is a choice of its own, so the form never writes a restriction nobody chose.
- **The server lists the choices.** Agents, sandboxes, data classes, severities and the roles that approve changes come from the names the trust core and the app accept. The form points out obvious mistakes while typing, but the server still checks everything, and when the trust core refuses a version its reason comes back on the form instead of an error page.
- **JSON stays, as a second view.** The same document can be read and edited as JSON in a tab beside the form, and the two stay in step.
- **Changes are listed in words.** A version's page lists what changed, setting by setting, with the line diff of the document still there for anyone who wants the exact text. Rule packs show their rules the same way.

**Trade-off:** every new rule field needs a place in the form. Until it has one, the form keeps the field as written and it can be edited in the JSON view.

## 0043 Incidents and monitors propose alerts and runbooks

V4's second item, built on 0041: PagerDuty incidents and Datadog monitors propose alerts and runbooks, through the same proposals and the same gate.

- **Two more kinds, each opted into.** A level's `improvements.alerts` names where an alert proposal may write, and `improvements.docs` where a runbook may. Nothing is read from PagerDuty or Datadog for a project until its rules give the kind its source can propose paths, and a run proposed as one kind may change only the paths every level gives that kind, as for tests. Rule versions that name neither keep their fingerprints.
- **The trust core decides what a signal proposes, from one fact.** A resolved PagerDuty incident that a person opened means no alert caught the problem, so it proposes an alert. One that an integration raised proposes a runbook for whoever is paged next. A Datadog monitor that triggered in the last 14 days and is OK again proposes a runbook. PagerDuty doesn't publish its list of trigger sources, so Tollgate reads only whether the first trigger's agent was a person (`user_reference`); anything else counts as monitoring, which proposes the more modest of the two.
- **Read narrowly, as for Sentry.** From PagerDuty: the incident's number, link, title, service, urgency, when it was opened and resolved, and whether a person or which integration raised it. Never its description, notes, alert details, assignees, or the contents of its log entries. From Datadog: the monitor's name, type and query, and when it last triggered. Never its message, which holds notification handles, nor its notifications or creator. Each field goes through the same one-line, capped draft in the trust core, with hidden text removed and reported.
- **Each incident or monitor once.** Like a Sentry issue, each is proposed once, even if a monitor fires again later, so a dismissed runbook stays dismissed. Hourly, 14 days back, at most 10 proposals per project from each source.
- **Setup.** PagerDuty takes a read-only REST API key, and a project names its service by ID. Datadog takes the address of the site people sign in to, from which Tollgate works out the API's, and an API key with an application key scoped to `monitors_read`; a project names the tag that marks its monitors, such as `service:api`. Both Datadog keys are kept together in the integration's one encrypted token, and saving one without the other is refused. `tollgate:signals` names each project's sources, and a source left out is no longer read. A source that can't be read is reported and doesn't stop the others. Runs from either post no comments back.

**Trade-off:** the agent still reads incident titles, which an Events API payload or an email can set, and monitor queries, which can name hosts or customers; the person starting the run reads the same text first, and the gate and the narrowed scope stand behind them. A person opening an incident for a reason no alert could catch still gets an alert proposed, which the agent is told to decline when nothing measurable would have caught it. A monitor that keeps firing gets one runbook proposal. Tested against faked APIs built from PagerDuty's and Datadog's references, not yet against live accounts. Datadog's reference doesn't say whether `last_triggered_ts` counts seconds or milliseconds, so Tollgate reads either.

References: PagerDuty [list incidents](https://docs.pagerduty.com/developer/api/reference/rest/incidents/list-incidents), [log entries](https://docs.pagerduty.com/developer/api/reference/rest/incidents/list-incident-log-entries) and [authentication](https://docs.pagerduty.com/developer/authentication); Datadog [monitors search](https://docs.datadoghq.com/api/latest/monitors/monitors-search/), [monitor search syntax](https://docs.datadoghq.com/monitors/manage/search/) and [authentication](https://docs.datadoghq.com/api/latest/authentication/).

## 0044 What became of each signal after its improvement merged

V4's last item: the metrics page shows whether the signals behind merged proposals came back (0041, 0043).

- **Once, two weeks after the merge.** Like a post-merge audit (0040), each started proposal whose run's change merged is followed up once, 14 days after the merge or at the first daily check after that. Merges older than 90 days are skipped. A source that can't be read is reported and asked again the next day. A proposal that wasn't started, or whose change didn't merge, isn't followed up.
- **What "came back" means, for each kind.**
  - A regression test: Sentry saw the error again after the merge, going by the issue's last-seen time.
  - An alert: a person opened another incident on the same PagerDuty service after the merge, so people still noticed something before monitoring did. This is about the service, not one problem: PagerDuty can't say whether a later incident is the same problem.
  - A runbook for an incident: an incident with the same incident key, or without one the same title, opened on the service after the merge. Tollgate also records how many minutes the original and the first recurrence took to resolve, since a runbook should shorten that rather than stop the problem.
  - A runbook for a monitor: the Datadog monitor fired again after the merge, read through the project's monitor tag.
- **On the record.** The outcome is stored with the proposal, journaled on its run as `improvement.followed_up`, and shown on the proposal page, under a stepper from proposed to followed up. The metrics page shows, for each kind, what became of the proposals made in the window as one bar: stayed away, came back, merged and due a follow-up, started and not merged, waiting for a person, or dismissed. Each part's count and share show on hover, and a table view gives the same numbers. It lists the signals that came back, with a runbook's resolve times before and after as two bars.
- **Read the same way.** `tollgate:follow-up-proposals` runs daily with the same read-only credentials. It reads only times, incident keys, titles and whether a person opened an incident, and nothing it reads reaches an agent. The decision is made in the app: it judges nothing that gets delivered.

**Trade-off:** "stayed away" means not seen again in the source within the window, not proved fixed: an error can stop because traffic changed, and a service can be quieter for other reasons. The alert measure is service-wide. A monitor no longer under its project's tag, or a Sentry issue that was deleted, can't be followed up: it is reported each day until its merge is 90 days old. Tested against faked APIs, not live accounts.

## 0045 The runs pages show each run's steps, read from its journal

The Runs list was a table of statuses, and a run's page showed its journal as raw entries. Neither showed at a glance what is running, what waits for a person and where a run stopped.

- **Steps from the journal.** Each run's steps follow its mode: sealed, agent, scope check, then for assist runs verification and finished, and for build runs verification, approval, delivery and merge. An analyze run ends after the scope check. A step is done when the journal records it: `sealed`, `agent.finished`, `scope.checked`, `verified`, `approved` and `delivered`, with the run's merge outcome for the last step. An entry with `passed: false` marks where the run stopped. So does a run that was rejected, failed or blocked, at the first step not done. Otherwise the first step not done is the one the run is on or waiting for.
- **The agent's entry says whether it passed.** `agent.finished` now records `passed`, so a run whose agent failed shows that step as where it stopped. Older entries have no `passed`, and a run that failed shows as stopped at its first step not done either way.
- **Display only.** `actions::progress` reads what the workflow recorded and decides nothing. Approvals, scope checks and delivery stay where they are.
- **What the list counts.** Runs queued, running or approved and delivering, and runs waiting for approval, right now; runs delivered or finished, and runs rejected, failed or blocked, whose status changed in the last seven days. Only the person's own organizations' runs are counted.
- **Live while something runs.** The list refreshes every 4 seconds while any run on it is in progress, and a run's page every 3 seconds while that run is. They stop when nothing is.

**Trade-off:** the list still shows the latest 100 runs, and its filters work only on those. Refreshing reloads the page's props, which costs a query for each count and one for the steps' journal entries, while someone has the page open.

## 0046 Contributions are signed off under the DCO, with no CLA

The plan left open whether contributors sign off under the Developer Certificate of Origin or sign a contributor license agreement. They sign off: every commit carries a `Signed-off-by` line (`git commit -s`), as `CONTRIBUTING.md` asks.

- **Why not a CLA.** A CLA asks contributors to sign an agreement with the project before their first change and needs a bot or a person to collect signatures. The DCO asks only that each contributor certify, commit by commit, that they have the right to submit the change under the project's license, which is enough for an Apache-2.0 project that doesn't plan to relicense.
- **What it rules out.** Without a CLA the project can't relicense contributed code without each contributor's agreement.

**Trade-off:** a sign-off is a statement, not a check: nothing proves the person signing had the right to. That is the same for a CLA.

## 0047 The console's other pages show state the way the runs pages do

After the runs pages (0045), the Proposals, Rules, Models and Integrations pages were still tables or plain lists. They now use the same pieces: count tiles that filter, filter tabs, a status dot and a strip of steps.

- **Proposals.** Each proposal's way from proposed through started and merged to followed up, with where it stands in words: waiting for a person, its run in progress or waiting for approval, merged with the follow-up due, stayed away or came back, dismissed, or its run stopped. The list now carries each proposal's run status, whether its change merged, and its outcome.
- **Rules.** Rule sets drawn by level, organization, team and repository, each with the version in force and how many versions wait for a second admin or run in shadow. A set's versions show as a timeline, newest first.
- **Models.** The month's spend and reservations as one bar against the limit, warning from 80%, and each route as a card with its prices, the most sensitive code it may see and whether its key is set on this server. Routes are sorted by price, but the page doesn't say which one a run gets: that depends on the run's rules, data class and estimate.
- **Integrations.** Every provider as a tile, grouped as code hosts, trackers and production signals, showing whether it is connected, with a button that picks it in the form.
- **Display only.** These read what is stored and decide nothing. The new list data is scoped to the person's own organizations, like the lists themselves.

**Trade-off:** the Proposals counts cover only the latest 200 proposals, the ones listed.

## 0048 A blue palette, with icons and service logos kept in the repository

The console and the site move from one green to a palette of navy #091540, royal blue #1b2cc1, periwinkle #7692ff and light blue #abd2fa. Each colour has one job, and the theme names the job, not the colour, so a later palette changes only `app.css`:

- **Royal blue (`sign`)** is the primary colour (buttons, links, the logo) and marks what is done. White text on it is 9.7:1.
- **Navy (`ink`)** is the text colour, 17.6:1 on white.
- **Periwinkle (`live`)** marks work in progress: running runs, the step a run is on, started proposals. Its marks are 2.9:1 on white, so they always sit beside words, and text in that role uses a deeper blue, #3f57d9 (`live-deep`, 5.9:1).
- **Light blue (`good`)** fills success (approved, passed, connected) and money reserved by running agents, always with dark text. A paler blue (`tint`) sits behind the current navigation tab, and the page is a light blue wash.
- **Amber and red** stay as the colours for waiting on a person and for stopped. They are never reused for anything else.

The proposal outcomes chart on Metrics uses navy, amber, royal blue, periwinkle, light blue and grey (#7e848f). Every pair, not only neighbouring parts, passes the colour-vision checks, which the old green ramp did not. Each part also has its name in the legend, its count under the bar and a table view.

Navigation, count tiles, steps and statuses gain line icons. Integrations and model routes show each service's logo, and each proposal shows the logo of the service its signal came from.

- **No new packages.** The icons and logos are SVG drawn in two components, `icons.tsx` and `logos.tsx`, holding only the shapes used. Their sources and licences are recorded in NOTICE and LICENSES/: Lucide (ISC), Simple Icons (CC0), Devicon (MIT) and Lobe Icons (MIT). A new provider needs its logo added by hand; until then it shows its initials.
- **Logos name services and nothing more.** They are their owners' trademarks and stay in each brand's own colours, unaltered. Claude Code and Anthropic have signs of our own instead: see 0126.

## 0049 The remaining pages in the same visual style

Metrics, Start a run, the rule version and replay pages, a proposal's page, the rules editor, sign-in and the error page take the style of 0047 and 0048, so every page of the console shows state the same way.

- **Metrics** opens with four tiles (runs, time to delivery, time to merge, wait for review), then a bar of where the runs are now in the Runs page's groups and colours, a card for each guardrail with what it counts, review load as bars per reviewer, and the audits as stacked bars by risk band and bars of how often each risk factor's changes were not kept. Every bar has a legend and a table view or the numbers beside it. The page shows what the metrics already measure; nothing new is counted.
- **Start a run** shows trackers, modes and agents as cards to click, each agent with the logo of the company that makes its CLI and the project's own command and ACP agents with an icon. The form sends the same fields as before.
- **A rule version** shows its status as a mark beside its number, and a shadow version how many of the runs checked it would have stopped, as a bar. **The replay** counts what would now be stopped, now be allowed or stay the same, as filters, and shows each run's verdict then and now.
- **The run's agent** shows its logo on the Runs list and the run's page.
- **A proposal** shows its source's logo, the paths it may change as chips per level, and its follow-up with icons. It picks its agent from the same cards as Start a run, limited to the agents the rules allow. **The rules editor** gives each section an icon, in its card and in the side menu.
- **Sign-in and errors** carry the gate mark. The console and the site use it as their favicon, in place of the framework's.

The Claude logo comes from Simple Icons (CC0), and the new icons from Lucide (ISC), both already credited in NOTICE. As in 0048, no package was added.

## 0050 Declining a change waiting for approval

Until now a change waiting for approval could only be approved: one nobody wanted waited for ever. Now someone can decline it, saying why. The run ends as `declined`, its journal records who declined it, the candidate and the reason, its files are removed and nothing is delivered. Its workflow, waiting on the candidate's approval token, receives a decision with no approval and ends without delivering.

- **Who may decline.** Anyone whose role lets them approve changes, in a browser session, as for approving. API tokens can't. The requester may decline their own change even where the rules need someone else to approve it, because declining only ever stops work and never delivers anything.
- **First decision wins.** Declining and the approval that meets the last requirement both claim the run by moving it out of `awaiting_approval` in one conditional update, so exactly one of them takes effect and the other is refused.
- **A reason is required**, up to 2,000 characters, so the person who asked for the change knows what to change.
- **Old decisions still read.** The value the workflow waits for keeps its `approval_id` field, now optional, so a decision stored before this change still reads as an approval.

Sending a change back to the agent with notes, the other half of V5's first item, comes next. It needs a new attempt in the same run with its own candidate.

## 0051 Sending a change back for another attempt

Instead of approving or declining a waiting change, someone who may approve it can send it back to its agent with notes saying what to change. The run ends as `sent_back`, its journal records who, the candidate and the notes, and the next attempt starts.

- **Each attempt is a run of its own**, linked to the attempt it answers by `previous_run_id` and numbered by `attempt`. The plan said "a new attempt in the same run". A run holds one sealed tree, one patch, one report, one budget reservation, one set of worker jobs and one metered gateway, and each of those is keyed to the run. Reusing it would mean rekeying all of them per attempt and keeping each attempt's history somewhere new. A linked run gets all of that for free: its own scope check, verification, reviewers, budget and candidate. To read as one change, the runs list shows only each change's latest attempt, and every attempt's page shows the whole chain with its notes and outcome.
- **Same source, current rules.** The next attempt is recorded with the commit the attempt it answers sealed, and seals exactly that commit even if the branch has moved. It runs under the rules in force when it starts, like any new run, and keeps the original requester, so separation of duties is unchanged.
- **The task** is the ticket, then the notes. The agent also gets the change that was sent back for reference, unless it is over 32 KiB, since the task reaches the agent in an environment variable. AI reviewers judge the change against the ticket and the notes.
- **The candidate binds the attempt.** A later attempt's candidate hash uses a new domain, `tollgate.candidate.v3`, over everything before plus the attempt's number, the SHA-256 of its notes and the hash of the candidate that was sent back. No approval of an earlier attempt applies, even when the patch comes out byte for byte the same. A first attempt hashes exactly as before, so stored candidates still match.
- **The rules cap attempts.** `review.attempts` sets how many attempts a change gets, the first included: three when no level says, between 1 and 10, and the fewest any level allows wins. The trust core decides whether a run may be sent back (`Review::may_send_back`). At the cap, people can still approve or decline. The field is left out of a rule version's fingerprint when unset, so older versions keep theirs.
- **Who and how**, as for declining (0050): a browser session and a role that may approve, never an API token. Sending back and the last approval each claim the run with one conditional update. If the next attempt can't start, for example because the rules no longer allow its agent or the budget is spent, the claim is undone and the change waits for a decision again.

## 0052 Telling people when they're needed

Until now someone only learned that a change was waiting for them by opening the console. Tollgate now tells the people who can act, as soon as there is something to act on.

- **Five events.** A change waits for approval (`run.awaiting_approval`), a rule version waits for a second admin (`rule_version.awaiting_approval`), a proposal waits to be started (`proposal.waiting`), a run failed (`run.failed`) and a run was blocked, by a scope rule or because delivery found the stored change no longer matched its approval (`run.blocked`).
- **Only the people who can act.** A waiting change goes to the members who may approve it now: their role approves changes, their approval would count toward something still needed, the rules let them approve it (so the requester only where `requester_may_approve` allows) and they haven't approved it already. A rule version goes to the members who approve rules, except the one who proposed it. A proposal goes to the members who start runs. A failed or blocked run goes to the person who started it, and a blocked delivery also to the chief engineers, because it means someone changed stored artifacts.
- **Each person chooses.** For each event, each person picks email, Slack and Teams, on the Notifications page. Email goes to their account's address and is on for every event until they turn it off. Slack and Teams go to an incoming webhook of their own, which they paste once. (At Slack they can choose the channel there instead: see 0118.)
- **Shared channels.** A chief engineer can add Slack and Teams incoming webhooks for the whole organization or for one team (the team a project or rule set names), and outbound webhooks for other systems, each with the events it receives. Every member sees where messages go, never the addresses.
- **What a message says.** The title (the tracker ticket's title, or "Run #12"), the project, the risk score, what is still needed and a link to the console. Never the patch, the task, the notes, a failure's text or hidden text: titles go through the trust core's ticket inspection and keep only their first visible line. Nothing can be approved from a message: it carries a link, not a button that acts, and approving still needs the code on the run's page.
- **Addresses are secrets.** Webhook addresses and signing secrets are stored as `Encrypted<String>`, never sent to a browser or an API client after they are saved, and never logged: requests redact their URL, and the page shows only the host and the address's last four characters. Slack addresses must be `https://hooks.slack.com/…` and Teams addresses an incoming webhook or workflow at `*.webhook.office.com`, `*.logic.azure.com` or `*.api.powerplatform.com`, so a member can't point Tollgate at an internal service. Outbound webhooks must use HTTPS. Managing shared channels needs a browser session and the chief engineer role, as integrations do.
- **Signed webhooks.** Each outbound webhook has its own secret, which the browser generates for the chief engineer to copy before saving, so the server never shows it. Each request carries `Tollgate-Signature: t=<unix time>,v1=<hex>`, the HMAC-SHA256 of `<t>.<body>` under that secret, with `Tollgate-Event` and a `Tollgate-Delivery` ID. A receiver checks the signature and refuses old timestamps.
- **Never in the way.** Every message is queued through the framework's notifications, one job per recipient and channel, three tries 10 seconds and then a minute apart. Each job holds its address and message encrypted with the application key. Sending is the last thing a step does and its errors are logged and dropped, so a provider that is down never fails, slows or blocks a run. With the in-process `sync` queue used in development, a message is tried once.

HMAC comes from `aws-lc-rs`, already a dependency; no package was added.

## 0053 Services for checks

A project's checks often need a database or a cache, and until now they could only run tests that need nothing. The rules can now declare the services checks need, and verification starts them beside its sandbox.

- **Services are rules.** A rule version lists `services`, each with a name checks reach it by, an image pinned by digest, the port it listens on, its own environment and the variables checks get to connect (`connect`). They are declared in the console like every other rule, so a second admin approves them and the candidate binds them: the rules fingerprint covers them, and a rule version without services keeps the fingerprint it had. Nothing about services is read from the repository, since the agent can write the repository; a `docker-compose.yml` or `.tollgate/services.json` in it does nothing. Levels add services as they add checks, a level that declares a name differently is refused, and a run has at most eight.
- **A password for each run.** `{password}` in a service's environment or in what checks get stands for a password the trust core makes from `/dev/urandom` for that run alone, so no credential is written down anywhere. Values that hold it go to Docker through the client's environment, never its arguments, and reach the checks as secrets. A service's command can't hold it, because the host shows process arguments to anyone listing processes. Nothing keeps it: reports hold only output hashes, and the agent's answer and failure are cleaned of it, as of the gateway token.
- **A network that reaches nothing else.** Docker starts each service under the sandbox's runtime, on an internal network made for that verification: every capability dropped but the five an official database image needs to take its data directory and drop to its own user, no privilege escalation, memory, CPU and process limits, no published ports, no container logs. The network has no gateway, relay or other container on it, so a service reaches neither the internet, the host nor the model gateway. Checks join it as well as having no network of their own, and find each service through their hosts file, which also works under gVisor. A helper container, the gateway relay's pinned BusyBox, waits until each service accepts connections, for up to 90 seconds. Every container, its data and the network are removed when verification ends, whatever happened.
- **Shared across one verification's checks**, started once and removed after the last, so a suite with several checks waits for its database once.
- **The report names them.** A verification report lists each service and its image, and its hash covers them; a report without services hashes as before. A report a worker sends must name exactly the services the rules require, with their images, or it counts for nothing, as with checks (T20).
- **Only where they can be kept apart.** The Docker driver starts services. The local driver, which isolates nothing, and E2B, whose sandboxes have no private network of their own, refuse, and the run fails saying the checks need services. So does a run whose sandbox reaches the gateway by name.
- **Agents get their own copies where the rules allow.** `agent_services` lets an agent work against its own copies of the services, started beside it with passwords of their own, on a network of their own, and removed with it. Any level saying no wins, and saying nothing anywhere means no. The agent never reaches verification's services, so nothing it leaves in a database can change what the checks see.

The console offers PostgreSQL 17, MySQL 8.4 and Redis 7 pinned to images Tollgate was tried with, and any other image pinned by digest.

## 0054 Agent scorecards

A chief engineer choosing between agents and model routes had only the organization's totals to go on. The metrics page now keeps a scorecard for each agent on each model route, for the whole organization and for each project, over the same window as the rest of the page.

- **Build runs only.** Analyze and assist runs deliver nothing, so they have nothing to score.
- **Each run counts once, under the agent and route it ran with.** A change sent back is another run, and its next attempt can take another route, so a change sent back on one route and delivered on another counts on both, once each. A scorecard shows what became of its runs as parts of one bar (delivered, sent back, declined, stopped, still going), so a sent-back attempt is visible rather than hidden in a share. The share delivered is of the runs that ended.
- **First attempts are scored on their own.** Of the first attempts a person decided on (approved, declined or sent back), the share approved. A first attempt stopped by the scope check or a failed check never reached a person, and is counted as stopped instead. A run blocked at delivery had been approved.
- **Audits and cost.** What audits found of the changes a scorecard delivered, and everything its runs spent, failed and sent-back attempts included, over the changes audits found kept. Audits come two weeks after the merge, so recent changes are counted as delivered but not yet audited, and the page says how many were. The agent's own spend is counted, not its reviewers', which the rules choose apart from the agent.
- **Time to delivery runs from the first attempt**, following each attempt back to the one it answered, so a send-back counts against the change. The organization's time to delivery still runs from each run's own start.
- **Too few runs are named.** A scorecard with fewer than ten runs says it is too few to compare, as a risk band needs ten audited changes.
- **Scorecards only report.** No route, rule or budget reads them. Moving runs to another agent or route stays a rule change that a second admin approves, so an agent that does well on paper can't route more work to itself. Sending a share of runs to a challenger route, to compare them fairly, is still an open question.

## 0055 Rules from a policy repository

Some teams keep policy in Git and review it like code. An organization can now link one repository on a connected code host, with a branch and a folder, as its policy repository. What the repository says becomes a draft. The console still decides what is in force.

- **One file per rule set, naming it twice.** Each `.json` file directly in the folder holds `rule_set`, the rule set's ID; `name`, its name, which must match too, so a file copied for the wrong rule set is caught; and `rules`, what a rule version says. Any version downloads from the console as that file, so a repository starts from what is in force. Rule sets are never created from the repository. The files are JSON because the app reads JSON without another dependency; the console's forms stay the way most people edit rules.
- **Tollgate reads the branch itself, and only the branch.** Every five minutes, and when a chief engineer asks, it fetches the branch's tip shallowly through the organization's integration, into a throwaway repository with no hooks or configuration, over HTTPS only in production. The trust core reads the files at that commit through the git directory alone: regular files directly in the folder, each at most 64 KiB, and at most 100 of them. A link, a submodule or a file too large is refused by name, never followed or cut short. Open pull requests are never read: what one proposes isn't agreed until it merges, and a branch under review can say anything.
- **A changed file becomes a draft, and nothing else does.** Each file is compared with the same rule set's file at the last commit read. When its rules changed, Tollgate drafts a version at the new commit, unless those rules are already in force or waiting for approval. A file that doesn't parse, has a field Tollgate doesn't know, names a rule set the organization doesn't have or by the wrong name, or holds rules the trust core refuses drafts nothing, and the rules page lists it with why. Two files for one rule set are both refused. An open draft is superseded when its file changes again or goes.
- **Two people in the console, as always.** A draft changes nothing. A chief engineer reads how it differs from the version in force and proposes it exactly as written, or doesn't; a second admin approves the version. Neither step can come from the repository or an API token. A code host can't prove who wrote a commit, so a commit's author counts for nothing: the two people who count are both in the console, and the one who proposed can't approve. The version records the commit it was drafted at.
- **The repository doesn't own the rules.** A version proposed in the console still takes effect as before, and each rule set's page says whether the version in force matches the repository's file. Unlinking stops the reading and keeps every draft and version.

See THREAT-MODEL.md, T29.

## 0056 Exporting the journal and evidence

Compliance teams keep their records in a SIEM or in object storage, not in Tollgate's database. A chief engineer can now send an organization's record to Splunk, Datadog, Elasticsearch, any HTTPS endpoint that takes signed JSON, or an S3-compatible bucket.

- **Three kinds of record, sent as they are stored.** Each record is one JSON object with `key`, `type`, the organization's ID and name, and `at`.
  - A `journal_event` is one event of a run's journal: `run` (its ID and project), `seq`, `kind`, `payload` exactly as stored (a string of JSON), `prev_hash` and `hash`.
  - An `evidence` record is a delivered change's signed DSSE envelope. It follows the `evidence.issued` event whose statement digest it matches.
  - An `organization_event` comes from the organization's own journal, new in this change and chained the same way. It records rule versions proposed and approved (put in force, with the versions they retired), policy repositories linked and unlinked, exports added and removed, and retention changes, each with who did it.

  Journal payloads hold only hashes of what agents and checks printed, of the task and of findings, and they name a ticket by its reference and digest. The exceptions are what a reviewer writes in the console: the notes a change is sent back with and the reason it is declined go as written, because a payload must stay exactly as it was hashed. (The next attempt's own `run.submitted` holds only the notes' hash.) So events go out verbatim, and nothing exported holds the patch, the task, hidden text, tokens or keys.
- **A receiver checks the chain itself.** `hash` is SHA-256 over five fields, each written as its length in 8 big-endian bytes and then its bytes:
  1. `tollgate.journal.v1`;
  2. `seq` in decimal;
  3. `kind`;
  4. `payload` exactly as sent;
  5. the previous hash's 32 bytes (zeros for the first event).

  Each run's journal is its own chain, and so is the organization's. A gap, an edit or a reordering breaks every hash after it. An evidence envelope verifies against the public key at `/api/evidence/key`.
- **In order, at least once.** Every minute, `tollgate:export` sends each destination what lies past its two cursors: one over its organization's run events and one over the organization's journal.
  - Records go in batches of up to 200 of each, oldest first. A cursor moves only once its batch is accepted.
  - A new destination starts from the beginning, so it gets the whole record.
  - Events younger than ten seconds wait, so an event whose transaction commits late can't be skipped past.
  - A batch is retried until it's accepted, so a receiver may see a record twice. Each record is keyed by its journal hash, or by its evidence statement's digest. Each batch is named by a hash of its keys, sent as `Tollgate-Delivery` and used as the object's name in a bucket. A batch retried before anything new arrives writes the same object; one that picked up newer records too writes a new object, whose repeats the keys identify.
- **Each destination in its own format.**
  - Splunk's HTTP Event Collector: one event per record, with source `tollgate` and sourcetype `tollgate:<type>`.
  - Datadog's log intake: each record as a log's message, tagged with its type and organization.
  - Elasticsearch's bulk API: each record created with its key as its ID, so a repeat is refused as a conflict, and that refusal counts as success.
  - Any other endpoint: a JSON body `{"delivery", "records"}`.

  Every HTTPS delivery carries `Tollgate-Signature`, the same HMAC-SHA256 that webhooks use, under the destination's own secret. A bucket gets one NDJSON object per batch at `<prefix><organization>/<YYYY>/<MM>/<DD>/<batch>.ndjson`, signed with Signature Version 4 and carrying its SHA-256 checksum. aws-lc-rs, already a dependency, computes the HMACs, so no dependency was added.
- **Retention locks objects.** An organization's retention period is set by a chief engineer, from 1 to 3650 days. It is how long a bucket that locks objects keeps each one.
  - Each object is written with the destination's lock mode, governance or compliance, and a retain-until date that far ahead.
  - A destination can lock objects only once a retention period is set, and the period can't be removed while one does.
  - Tollgate deletes nothing when the period ends. The bucket's own lifecycle rules can.
- **A destination that fails never holds up a run.** Exporting only reads the journal, and runs never wait on it.
  - A failed batch waits 1, 2, 4 and so on, up to 60 minutes, before the next try.
  - The console shows, for each destination, what it was sent, what waits, how far behind it is and why it last failed. The reason is in Tollgate's words only ("The collector answered 503."), never the destination's answer.
  - Redirects aren't followed. A chief engineer can ask for a retry at once.
- **Credentials stay in.** Tokens, API keys, secret access keys and signing secrets are stored as `Encrypted<String>`, never shown again and never logged, and requests redact their URL.
  - Adding, removing and retrying need a chief engineer in a browser.
  - Chief engineers, rule approvers and auditors can see the page.
  - No API token reaches any of it.

See THREAT-MODEL.md, T30.

## 0057 Challenger routes

Every build run takes the cheapest route its rules allow, so the scorecards only ever show the agents and routes the rules already pick. To compare another agent or model fairly, a level of the rules can now send a share of build runs to a challenger.

- **The rules name it.** Any level can say `"challenger": {"agent": "codex", "route": "opus", "share": 10}`.
  - It names an agent, a model route or both. The share is the percent of build runs it gets, from 0 to 100.
  - The most specific level that names one decides. A share of 0 turns off a challenger that a more general level names.
  - A version is refused when it's proposed if the share is over 100, if it gives a share but names neither an agent nor a route, or if it names an agent Tollgate doesn't have. Whether the route exists, and whether every level allows the challenger, is checked for each run, since routes and other levels change.
  - The challenger is part of the rule version, so it goes in force only once a second admin approves it. It isn't part of the fingerprint a candidate binds (scope, checks and services), so naming one or changing its share never reshuffles the draw: only the share moves.
- **Nobody picks which runs go.** The trust core's `routing::draws_challenger` hashes the change's first run ID with the rule fingerprint, under its own domain, `tollgate.challenger.v1`. It takes the first 8 bytes as a big-endian number. The change goes to the challenger when that number modulo 10,000 is under the share times 100.
  - The same change always draws the same way.
  - Raising the share only adds changes, so a run drawn at 10% is still drawn at 20%.
  - The run ID comes from the database, after the run is recorded, so neither the requester nor the agent chooses it.
  - Analyze and assist runs never draw.
- **Every attempt of a change stays on its side.** A sent-back attempt takes its first attempt's draw. It starts from the usual agent, then moves to the challenger again only if the draw sent it there.
  - If the rules no longer name the same challenger, an attempt drawn for it takes the usual route, and its draw says "the rules no longer name this challenger".
  - A change that drew the usual route stays there.
- **A challenger runs only where every level allows it.** The trust core's `routing::challenge` decides, before the run starts.
  - Every level must allow its agent, and every level must accept the run's sandbox. A worker's sandbox is checked as it takes the job, as for any run.
  - The named route must exist and pass the same checks as any route: the models every level allows, the repository's data class, the agent's provider, and the run's budget for its estimate. With no route named, the cheapest route that passes is taken.
  - An ACP challenger needs the project's command.
  - Otherwise the run keeps its usual agent and route, and its draw says why, in Tollgate's own words ("opus: the rules do not allow this model").
  - The budget held for the run is the same either way.
- **The same gate.** A challenger's run is checked, verified and approved like any other run, under the same rules. The draw is in the run's `run.submitted` event and in a new `agent_runs.challenger` column: the level, the challenger, its share, whether the change was drawn, why it didn't run if it didn't, and the usual agent. The run page marks a challenger's run, and its approval form says so.
- **The scorecards only report.** The metrics page adds a comparison for each challenger. It covers the build runs in the window whose rules named that challenger, so both sides come from the same projects, the same window and the same rules.
  - The challenger's side is the runs that drew it and ran it. The usual side is everything else: runs that drew the usual route, and runs drawn for the challenger that a level didn't allow.
  - Each side shows what became of its runs, the first attempts approved, what audits found, the cost per kept change and the time to delivery, with a warning under ten runs.
  - Nothing reads the comparison. Making the challenger the usual route is a change to the rules' agents or models, which a second admin approves.
- No dependency was added.

See THREAT-MODEL.md, T31.

## 0058 A person's own ChatGPT plan

Many developers already pay for a ChatGPT plan that includes Codex, and a single developer has little reason to buy API credits as well. OpenAI lets open-source tools offer "Sign in with ChatGPT" and spend the person's plan on their own requests, so a Codex run can now use the plan of whoever starts it.

- **A route says so.** A model route whose credential is `plan:chatgpt` is paid by the plan of the person who starts the run. Only OpenAI's API can have one. The rules treat it like any other route: every level must allow its model, and the repository's data class must fit.
  - It costs the organization nothing, so it is the cheapest route for anyone who has connected a plan. Everyone else passes over it, with the reason in the run's routing. Where plan routes are the only ones, an agent tied to no provider still runs for people without a plan, and reaches no model, as it did before the route existed.
  - A run's AI reviewers and the later attempts of a change use the plan of the person who asked for the change. A run started with someone's API token counts as theirs.
- **The person connects it, in a browser.** On the Accounts page they sign in at OpenAI and allow Tollgate. There is one plan for each person, for every organization they are in. Nobody else can see, use or disconnect it, chief engineers included, and API tokens can't reach it.
  - Tollgate registers itself for each person, as OpenAI asks of open-source tools, with PKCE, a state and a nonce. It checks the ID token's signature against OpenAI's keys. The trust core's `plan::accept` then checks who issued it, for which app, for which attempt and until when, and that it allows using the plan.
  - OpenAI sends people back only to `127.0.0.1`. When Tollgate runs on the person's own computer they come straight back. Otherwise the page asks them to paste the address their browser couldn't open, as OpenAI describes for a tool on a remote machine.
- **The agent never holds the sign-in.** It has its run's gateway token, as on any route. The gateway adds the person's access token to a request once it has passed every check, and sends it only to `https://api.openai.com/v1/responses`, whatever address the route holds. The only other calls it makes with a sign-in are to renew or end it, and to list the models the plan offers when someone adds the route.
  - OpenAI serves plans only to requests that ask it to store nothing, so the gateway refuses one that doesn't say `"store": false`. Codex CLI says it (`tests/agent_images.rs` runs the real CLI).
  - The access and refresh tokens are encrypted at rest. Access tokens are renewed five minutes before they end. A refresh token works once, so renewals of an account take turns under a lock.
- **Tokens are the limit, since there is no price.** The trust core's `plan::Allowance` decides, before each request:
  - each run has the route's limit, set by the chief engineer (5 million tokens on the form);
  - each person has a weekly limit, which only they set, over the last seven days. It is off until they set it.
  - A call whose use can't be read counts as everything the run had left. A call already under way can pass a limit, as it can pass a budget (0014).
  - OpenAI's own limits also apply, and Tollgate can't read them. When OpenAI refuses a request because of one, the Accounts page says so.
- **Who pays never changes during a run.** The run records its token limit when it starts. If someone edits the route so that somebody else would pay, the gateway stops the run. A challenger that changes who pays makes or releases the budget hold as it takes over.
- **A plan run is never shown as free.** Its run page, scorecard and evidence count tokens. A scorecard has a cost per kept change only when money paid for all of its runs, and tokens per kept change only when plans did. The cost per delivered change leaves out changes made on a plan.
- **Disconnecting** revokes the sign-in at OpenAI and deletes the tokens. The registration is kept, as OpenAI asks, so that signing in again doesn't register twice.
- **What the real OpenAI said**, on 2026-12-21, with a free ChatGPT account. It registered Tollgate and issued its ID, then refused the code that came with it (`invalid_grant`). Its documentation says to keep the ID and sign in again with it, so Tollgate now does that by itself, once. The second time, OpenAI's page said that a required permission is unavailable for this workspace and plan, and offered an upgrade. Why the first code was refused isn't known; the plan may be the reason for both.
  - Someone can only cancel on that page, which reaches Tollgate as a plain "access denied". So the Accounts page says what it may mean, and that another workspace, another plan or an API key can work.
  - Tollgate now names OpenAI's own error code when it refuses, on the page and in the log, but never the rest of its answer. What didn't work is shown in red, not in the box that says what did.
- OpenAI calls this a preview, and no plan has been connected or used for real yet: everything after the sign-in is tested only against a faked OpenAI. OpenAI asks apps that are paid for, or hosted for other people, to get in touch first, so do that before a whole team shares one server.
- No dependency was added.

See THREAT-MODEL.md, T32.

## 0059 Claude Code on the person's own computer

Someone with a Claude plan wants to use it for Tollgate's runs, as 0058 does for ChatGPT. Anthropic doesn't allow the same design: other products may not offer a Claude sign-in or route requests through a person's plan. Anyone may run the unmodified Claude Code signed in as themselves, though. So for this agent the person runs it, on their own computer, and Tollgate takes the change from there.

- **It is an agent, `claude-code-local`, whose job goes to a person.** The run seals its source and then waits, for up to seven days. Whoever started it runs `tollgate:claude`, which lays the sealed source out in a folder and starts their Claude Code there with the task. When they leave it, the command shows what changed and asks whether to hand it over, go on, leave it for later or give the run up.
  - It works where Tollgate runs on the person's own computer, since the command reads Tollgate's database. A shared server can't use it yet. Like every Tollgate command, it trusts whoever can run Tollgate there, and doesn't ask which of its users they are.
  - The folder is under `~/.tollgate/runs`, away from any project whose instructions Claude Code would read, and is removed after the hand-over. Files its `.gitignore` hides, such as installed packages, aren't part of the change unless they were in the source.
- **Tollgate never touches the sign-in.** It starts the program the person installed, without changing it, choosing how it signs in or passing any option that skips its permission prompts. It takes Tollgate's own settings, everything its `.env` set and every key its model routes use out of the program's environment, so Claude Code neither sees them nor spends the organization's API key by mistake.
- **It leaves the sandbox, so the rules must say so.** A rule, `own_computer`, allows it. The trust core's `own_computer::allowed` decides: any level saying no wins, saying nothing anywhere means no, and a level that limits sandboxes or models must allow it itself, because this agent escapes both limits. The model isn't checked, since only the person's Claude Code knows it. How sensitive the code may be still holds. It can't analyze, because all it hands back is a change, and it can't be a reviewer or a challenger, because nobody would be there to start one.
- **What comes back is checked like a worker's answer** (0036). The control plane rebuilds the change on its own seal, checks its scope and runs the checks in the sandbox, and a person approves the exact change. The terminal shows the same scope check first, only so a person learns early. The journal, the evidence, the run page and the approval form say it ran on the person's own computer, with no isolation. What was said in Claude Code isn't recorded: it is their conversation.
- **The person sets how much of their week it may use**, as a percentage. For a plan, Claude Code tells its status line how much of the week is used and when it resets. Tollgate's status line saves that, and hooks end the turn and refuse new prompts once the trust core's `own_computer::week_reached` says so. A run then doesn't open until the week resets or the person raises the limit. What was done can still be handed over, also after the terminal was closed.
  - The figure covers everything the plan is used for, not only Tollgate. It is off until they set it, and only they see it.
  - It arrives after each answer, so a long answer can pass the limit before the hooks stop the next step. Claude Code reports nothing for an API key, or before its first answer.
- **It helps protect the person's computer, but doesn't isolate it.** Tollgate's settings for the session turn on Claude Code's own sandbox for commands, keep it from editing protected paths, and keep it out of Tollgate's own files. The person's own settings and permission prompts apply on top. Anthropic says this sandbox isn't a security boundary, and on Linux it needs extra packages.
- **It is never shown as free.** Nobody counted its tokens or its cost, so scorecards say "not measured" and give no cost per kept change.
- **A session can end before its work is handed over.** Someone closes the terminal, or Claude Code restarts itself to change how it draws, which ends what it was doing. When the run is opened again with a change in its folder, Tollgate asks what to do with it before it starts Claude Code. With nothing changed yet, it tells Claude Code to go on with the task, which would otherwise only wait. The journal then gives the time of the last session only.
- Tested with a stand-in for Claude Code that takes its options, status line and hooks as its documentation describes them, and tried on 2026-12-21 with Claude Code 2.1.353 on a real plan: it did the task, its status line gave the same weekly figure as Claude Code itself, and the change passed the scope check and the sandboxed checks. The two restarts above come from that run.
- No dependency was added.

See THREAT-MODEL.md, T33.

## 0060 One person who holds every role

Tollgate's main user is one developer looking after their own projects. A rule change needs two people, so with one there was no way to change a rule at all, short of making a second account and approving as somebody who doesn't exist. That is worse than an honest exception: the record would say two people agreed. The owner approved letting a one-person organization approve its own rule changes, provided each is recorded as such.

- **Alone means exactly one member, and nobody arriving through single sign-on.** The trust core's `solo::approve_rules` decides. With single sign-on the identity provider says who belongs, and memberships come and go as groups change, so one member left there isn't one person.
  - It is decided when the version is approved, not when it is proposed. As soon as someone joins, a second admin is needed again, also for a change proposed before.
  - The role still counts: someone alone in an organization who may not approve rules can't. API tokens can't either, as before.
- **It says so for good.** The version is marked `self_approved`. A database constraint ties the mark to the facts: it must be there when proposer and approver are the same person, and can't be when they differ. The organization's journal, and so every export, carries it, and the console shows it on the version and in the rule set's history.
  - It isn't part of the rule fingerprint, which covers what the rules say, not who approved them.
- **Proposing and approving stay two steps.** Approval happens on the version's page, beside what it changes and the replay against recent runs. The pause to read is what one person can still give themselves.
- **Setup starts in the terminal.** `tollgate:setup` prints a signed link that works for an hour, and only until someone has an account. A setup page open to whoever comes first would give a new server on the internet to a stranger. The form makes the account, the organization and one organization rule set, all or nothing: agents may write anywhere a project doesn't protect, whoever asks for a change may approve it (with one person, nobody else could), and Claude Code on the person's own computer is allowed if they leave that switch on. The built-in protected paths hold as always.
- **Someone alone adds projects in the console.** A project names the image its checks run in, and an image whose test command always succeeds would get past checks two people agreed on. So in a team it stays with whoever runs Tollgate, through `tollgate:project`. The trust core's `solo::may_add_project` decides.
  - A folder on Tollgate's computer can be added only while nobody else has an account on that Tollgate, in any organization, since it is read as Tollgate itself.
  - Tollgate reads only the names of the committed files and the branches, with Git commands that run nothing the repository could set up. From those it suggests a check, an image and the paths to protect: the tests and the pipelines the repository has. The person sees and can change all of it.
  - The project gets a rule set of its own, put in force as the person's own approval, so its checks and protected paths are rules like any other.
- **The image is pinned when the project is added.** Docker is asked for the digest the name has now, first on this computer and then at the registry, and the project stores both. An image built on the computer has a digest only with Docker's containerd image store; without it the form says so.
- **Checks have no network, so packages go in the image.** The page gives a command that builds one, for npm, pnpm, Yarn, Cargo, Go modules, Composer, Bundler and `requirements.txt`. Each was tried on a small project under the sandbox's own limits. That is why Go's check sets `GOTMPDIR` (nothing in `/tmp` may be run) and PHP's copies `vendor` into the project. `pyproject.toml` gets none: installing it would put a copy of the project in the image, and its tests could pass on that copy.
- **A change to a folder is taken home by its owner.** Tollgate still writes only the approved patch and never touches the repository. The run's page gives whoever asked for the run one command that puts the patch on a branch, from the commit it was made on. Such a run ends at "Delivered", since nothing would ever tell Tollgate about a merge.
- Tested with stand-ins for Claude Code and the registry, and by hand from an empty database with a Node project, an image built on the computer and the real sandbox.
- No dependency was added.

See THREAT-MODEL.md, T34.

## 0061 A setup guide, and a helper that only fills in forms

Setting Tollgate up still meant knowing which of nine pages to open, in which order, and what to write there. The owner asked for an AI agent that helps with the setup and the configuration. An AI that changes settings itself would undo what Tollgate is for: it reads text other people wrote, and one wrong setting can send a token to a stranger or loosen a rule. So the helper fills in the forms people already use, and a person sends them.

- **The guide needs no AI.** It works out from the database which steps are done, on the way from the account to the first approved change, and shows them on the Runs page with one button for the next step. It disappears for good once someone has approved a change. A step counts only when it works: an AI is connected when a run could reach it, a code host when its token is there.
  - Connecting an AI is optional where the rules allow Claude Code on the person's own computer, since that is enough for a first run.
- **The helper has no tools.** It gets the conversation and a description of the setup, and answers with text and at most one form, as JSON. Tollgate reads that JSON itself, so every provider's answer is handled the same way, and nothing the model writes is run or followed. The console shows the form's values as a card. Its button opens the ordinary page with the fields filled in, and saving goes through the same checks and permissions as a form someone typed. There is no other way from the helper to the database than its own conversation.
- **The trust core's `helper` module decides what it may fill in**: which fields each form has, that no value is a secret, and what must come from the person.
  - The host of a service's address and the path of a folder must stand in what the person wrote in this conversation, as a word of its own. A token is pasted beside that address and sent to it, so an address the model made up could collect it.
  - An image must be one of Docker's official ones, or one the person wrote. A stranger's image could make every check pass.
  - Rules can only get stricter: it can add protected paths and checks, and lower limits. Raising a limit, removing a path or changing who may approve is done by hand. It can't ask for more approvers than the organization has, which would block every change. A draft of rules is made from the version in force and isn't shown over a newer one.
  - It can't approve anything, put rules in force, start a run or save a token, because no form it may fill in does.
- **Secrets stay out in both directions.** A message that holds something that looks like a token, a key or a password is refused before it is stored or sent, and the person is told to paste it into its form. Everything else the model is told goes through the same filter. The description of the setup leaves out email addresses, folder paths, tasks, code, prices and tokens; of a service it says only whether there is a token.
- **A form Tollgate refuses goes back to the model once**, with the reason. If the second one is refused too, the person sees that a form was held back and can read why.
- **It costs what a run would, from the same places.** It uses the cheapest model route the organization's rules allow for internal data: the person's own ChatGPT plan, within their weekly limit, or an API key, against the organization's monthly budget. Each call is held before it is sent and settled after, like a run's. A conversation ends at 200,000 tokens, one question is answered at a time, and a person can ask 30 a minute. A Claude plan can't be used, for the reasons in 0059.
- **It is for whoever sets Tollgate up**, a chief engineer in a browser session. API tokens can't use it. Someone who manages several organizations gets help with the first; the others are set up by hand until somebody needs more.
- Conversations are private to the person and stay until they start over. They aren't evidence and aren't exported: what counts is the form they send, which is recorded as always.
- Tested against faked providers, and in the browser with a stand-in for OpenAI. How well a real model follows the instructions hasn't been measured yet.
- No dependency was added.

See THREAT-MODEL.md, T35.

## 0062 Connect GitHub by allowing it there

Connecting GitHub meant making a token there, picking its permissions, choosing an expiry and pasting it, and a new token each time it ran out. The owner asked for what other tools do: open the service, allow it, done. The usual way needs an app registered once by the vendor, with a secret on the vendor's server. Tollgate has no such server, and a secret shipped in open source is no secret. GitHub has another way: a **manifest**, from which GitHub makes an app for whoever is asking.

- **Each organization gets an app of its own.** Tollgate sends the person's browser to GitHub with the manifest. They press "Create GitHub App" and choose the repositories, and GitHub hands the app's key straight to Tollgate. Nobody sees or copies a token. Afterwards it is the GitHub App connection Tollgate already had: the key signs in for tokens that last an hour.
- **The app may do what Tollgate does, and nothing else**: read and write contents, pull requests, commit statuses and issues. No workflows, no administration. It is private, so only the account it was made on can install it. Its webhook is off, and Tollgate drops the client and webhook secrets GitHub also sends, since nothing uses them.
- **What comes back in the browser decides nothing by itself.** The trust core's `connect` decides:
  - `accept`: GitHub's code counts only with the random value of a connection this person started, for this organization, within the hour, once. Otherwise a link could slip someone else's app into the browser, and approved code would go out with their key.
  - `counts`: only the account the app was made on. The address GitHub sends the person back to names an installation, but anyone can write an address, so Tollgate doesn't read it. It asks GitHub, signed in as the app.
- **What worked before keeps working** until the new connection does. The app's key waits in its own table, encrypted, until GitHub says the app is on a repository, and is deleted when the person gives up and pastes a token or disconnects. A token pasted later takes the app's place.
- **Whoever connects services does this**, a chief engineer in a browser session, as for a token. They can also disconnect: Tollgate deletes the key. The app stays on GitHub until its owner deletes it there, and the page says so.
- **A project on GitHub is picked from a list** of the repositories the connection reaches, up to a hundred. Any other path can still be typed.
- **Tollgate looks inside it first**, as it does in a folder. It reads the default branch's name and the names of its files, and suggests the check, the image and the protected paths from those. Until the live run the form suggested `tests/**` for every repository, and the owner's has its tests in `test/`, so its rules protected nothing while they looked as if they did. GitHub lists only part of a very large repository, so the usual places are then added to what it named. Tollgate can't look inside a repository on GitLab, Azure DevOps or Bitbucket yet: the form suggests the usual places and says that they are a guess.
- **A private repository on GitHub's free plan has no branch rules.** GitHub answers that with the same 403 as for a missing permission, and only its message tells them apart. The run's page now says which it is, instead of "HTTP 403".
- **The other services still take a token**, in a panel that opens the right page there, with the permissions filled in where the service allows it. Linear, GitLab and Sentry could work with one click once Tollgate is registered with each of them, which its owner has to do. Jira needs a client secret even then. GitHub Enterprise and GitHub without an app also take a token.
- Tested with a stand-in for GitHub that answers as its documentation says, and tried on 2026-12-21 with the real GitHub: it accepted return addresses on `localhost`, made the app, handed over its key and brought the person back connected. A run then started from an issue there and ended in a draft pull request by the app, whose files were the approved ones byte for byte.
- No dependency was added.

See THREAT-MODEL.md, T36.

## 0063 A dashboard first, and the menu down the side

People landed on the list of runs. It said how many changes waited for approval, not whether any of them waited for the reader, and rules, proposals and runs that need a person's own Claude Code each waited on a page of their own. The menu across the top had grown to nine links and wrapped on a narrower window. The owner asked why Tollgate doesn't start with a dashboard, as Laravel's starter kits do.

- **The first page answers "what do I do now?"** Its main list is what waits for the person who opens it: changes to approve, runs that wait for their Claude Code, rule versions to approve, proposals to start or dismiss. Each has one button, which opens the page where it is done. Nothing is approved from the dashboard.
- **It asks, and never decides.** An entry is there because the check behind its own page lets this person act: the role, and for a change also the trust core's separation of duties. If someone else has to approve it, the dashboard says only that a change waits for someone else. A run whose rules no longer read counts as that too, so one broken run can't keep the first page from opening; its own page says what is wrong.
- **The rest is what happened**: runs under way with their steps, runs done and stopped in the last two weeks, the changes delivered last, and what is used of the person's Claude or ChatGPT week. The month's budget shows only to people who manage it, as on the Models page.
- **The browser draws the days.** The server can't tell when a person's day starts, so it sends counts for each quarter of an hour, and the browser adds them up by its own calendar. A delivery counts on the day it was made, from the journal, not on the day it was merged.
- **The Runs page is now only the list.** Its count tiles and the setup guide moved to the dashboard (0045, 0061), and each tile opens the list with that filter.
- **The menu looks like the starter kit's, but is Tollgate's own.** The kit's sidebar needs shadcn/ui, Radix and Lucide's React package. Tollgate adds no packages for looks, so the menu is one small component with the icons already here. It has three groups, shrinks to icons on narrower windows, beside the open helper or when the person says so, and slides in from the left on a phone. Whether it is shrunk is remembered in the browser.
- The setup guide's progress shows at the foot of the menu on every other page until the first approval.
- No dependency was added.

## 0064 The 1.0 beta

**Decided:** December 2026.

v0.1.0 was an early preview, and everything planned for 1.0 has been built since. What is left needs people or accounts outside the project: a review of the threat model, a ChatGPT plan that OpenAI accepts, an API key for the setup helper, an E2B account.

- **It is `v1.0.0-beta.1`, a pre-release on GitHub.** The release workflow marks any tag with a hyphen that way. GitHub's "latest release" link skips pre-releases, so the README and the website link to the beta itself.
- **The release says what hasn't met a real service.** The changelog, the README and the website each name Codex on a ChatGPT plan, the helper's chat and the integrations tested only against faked services. A beta people can judge is worth more than one that sounds finished.
- **A database moves forward only.** Migrations carry a 0.1.0 database to the beta and there is no way back, so the changelog asks for a backup first.
- **The README installs the release with `gh release download`.** The Mac binary isn't signed with an Apple certificate, and macOS refuses such a program when a browser downloaded it. The GitHub CLI is already what checks the release's provenance.

**Trade-off:** a beta invites people to try features that only faked services have tested. They are named instead of held back, because trying them needs accounts the project doesn't have.

## 0065 A live map of the loop

**Decided:** December 2026.

The dashboard and the stepper say how far a run has got, in lists and bars. They don't show what the parts are, how a change goes round between them, or which rule made it stop. The owner asked to see where they stand, where the agent is now and what happens in the loop they set, and named the aim: all the systems working together toward development that runs by itself.

- **One drawing, three views.** The run's page shows one run in its loop. The dashboard shows the whole system, or every agent at once. The run's map takes the place of the stepper's section, and the stepper stays under it as the way to pick a step.
- **It shows only what is true.** A run's place comes from its journal, like the stepper's. Something moves only where work is under way: a run that ended lies still, and moves only while someone looks back at a step. A step that nothing is connected for says so and isn't counted as running by itself.
- **It says who does each step.** Ten steps, of which seven run by themselves and three need a person: starting the work, approving the exact change and merging it. The map names those three because they are the product's promise, not a gap in it. Automation planned but not built isn't drawn.
- **The loop is the run's own.** The page shows the rules the run started under, not today's, because those are what judge it. If they no longer read, the map says that nobody can approve the run.
- **The person's week stays theirs.** How much of a Claude plan is used shows only to the person who pays for the run.
- **Drawn with our own code.** The map is SVG in React components, with no package added. On a phone it shows the part around the current step and glides when that moves. Nothing moves for people who asked for less motion, every step's story is also in words beside it, and a button pauses it.
- **The README and the website show the same drawing**, exported from a trial copy with made-up runs.
- No dependency was added.

**Trade-off:** the pictures in `site/` are copies, so they have to be exported again when the drawing changes much.

## 0066 Autopilot: starting work and retrying failed checks by itself

**Decided:** December 2026.

The owner's aim is development that runs by itself. Two steps of the loop still needed someone to press a button although nothing about them needs judgement: starting a ticket the team already chose, and sending a change back when a required check failed. Approving a change does need judgement, and stays with people.

- **Off until the rules say so, and any level can say never.** A new `automatic` part of the rule document has two switches. Something is on where some level says yes and none says no, so an organization can forbid it for every project. The trust core resolves the levels (`automatic::Automatic::resolve`) and decides each start (`may_retry`, `Marked::may_start`). The part is left out of the fingerprint when absent, so existing rules keep theirs.
- **A failed check is tried again within the attempts a change gets.** The next attempt starts from the same sealed commit, for the person who asked for the change, under the rules in force now, with a budget reservation of its own. Both the run's own rules and today's must allow it, so turning it off stops retries at once. A change the gate refused is never retried: another attempt would only look for a way around the rule. An agent that hands in the same change again is stopped, because it would fail the same way. When no attempt starts, the journal says why and the person is told, as for any failed run.
- **The agent is told what the check printed; nobody else reads it as an instruction.** Check reports now keep the cleaned end of a failed check's output (`verify::printed`), outside the report's hash. The next agent gets it quoted, beside its last change. It never goes into the text AI reviewers judge the change against, nor into the journal, which keeps only its hash: code an agent wrote had a hand in it. The candidate binds what the attempt was told (`Attempt::after_failed_checks`).
- **A marked ticket starts in the name of whoever switched it on.** Someone who may start runs switches it on for a project, in a browser, never with a token. They are the requester of every run it starts, so their budget pays and separation of duties holds. Losing that right stops it. The agent on a person's own computer can't be chosen: nobody is there. (0068 changed this: the run is prepared and waits for them.)
- **Only tickets the team wrote start.** Nobody reads a ticket before it starts by itself, so the tracker's word on its author is kept beside its text, and the trust core holds tickets written outside the team, by bots, by someone the tracker can't name, or hiding text. They wait for a person, on the Autopilot page and the dashboard. GitHub says who belongs to a repository, GitLab who is a member of the project, Jira Cloud who is a customer or an app, and Linear who is a guest; a self-hosted Jira doesn't say, so its tickets wait.
- **Each ticket starts once, a few at a time.** A ticket already run, by anyone, is remembered and never started again. A project has one change from marked tickets under way at a time unless the rules allow up to ten; one waiting for approval counts.
- **`serve` looks every minute.** It is a tick, not a scheduled command, because a single developer's Tollgate often runs only `serve`. `tollgate:start-marked` does the same, and the page has a button to look now. A lock keeps two servers from starting the same ticket.
- **One page for it.** Autopilot shows both switches per project, what was found and why something waits, and links to the rules form with the switch already set. The live map counts starting the work as Tollgate's where marked tickets start by themselves.
- No dependency was added.

**Not decided here:** shipping a low-risk change with nobody approving it. That would change what Tollgate promises, and needs a decision of its own.

**Trade-off:** a ticket's author is only as trustworthy as the tracker's account of it, and anyone a tracker counts as a member can start a run by labelling a ticket. That is the same trust as letting them start a run, which they could already do; the Autopilot page says whose name runs start in.

## 0067 `serve` runs the timed jobs

**Decided:** December 2026.

Checking merges, the audit two weeks after a merge, follow-ups, production signals, policy repositories and journal exports were scheduled commands, and only ran with `schedule:run` from cron or `schedule:work` beside the server. One developer on their own computer runs `./tollgate serve` and nothing else, so none of them ran, and the metrics, audits and proposals stayed empty without saying why.

- **A tick inside `serve` starts the scheduler once a minute.** It looks every ten seconds and, at the first look in a new minute, starts `schedule:run` as its own process, as `schedule:work` does. A job that takes long, like an audit, never holds up the next minute. A key in the cache for each minute lets one server of several start it.
- **Each job runs on one runner a minute.** Every scheduled job is marked `on_one_runner`, and the cache store is the database, which every process shares. A cron entry or `schedule:work` beside `serve`, as the README described until now, still runs each job once.
- **Nothing is daily.** The scheduler doesn't make up a minute it missed, and a laptop is often asleep at midnight UTC. Audits, follow-ups and pruning now run every hour. They only do what is due and not done yet, so looking more often repeats nothing; a host that can't be read is asked again after an hour instead of a day. This replaces the daily checks of 0040 and 0044.
- **What the jobs log goes where `serve` writes its own.** They run with `--quiet`, so nothing is printed while they succeed; their errors and warnings appear beside the server's.
- No dependency was added.

**Trade-off:** a Tollgate that runs `serve` on many servers starts a scheduler process on one of them each minute, which then does nothing where another runner took the job. That is a process a minute, which a cron entry also costs.

## 0068 Autopilot prepares runs for a person's own Claude Code

**Decided:** December 2026. Changes 0066.

Autopilot refused the one agent a developer with a Claude plan and no API key can use: Claude Code on their own computer. For them both switches did nothing. Tollgate can't start that agent, and won't: Anthropic doesn't let other products hold a Claude sign-in (0059). Everything around it can still happen by itself.

- **The run is prepared, and waits for its person.** Where the rules allow people's own computers, marked tickets may use that agent. Tollgate records the run, seals the source and stops there, as it does for one the person starts. Whoever switched it on opens Claude Code with one command. The run waits seven days, on their dashboard and the Autopilot page, and takes the project's turn meanwhile.
- **A failed check prepares the next attempt.** The trust core no longer treats this agent differently (`may_retry`): the rules, the cap on attempts and the same change handed in again stop it as they stop any other. `tollgate:claude` offers the next attempt in the terminal that handed the last one over. On the `sync` queue such an attempt is waited for, so it is ready to be offered.
- **The person is told.** Nobody pressed start, so a new event, `run.waiting_for_person`, goes to that person, by email unless they chose otherwise, and to shared channels that ask for it. Someone who starts a run themselves is not told what they just did. People who saved their choices before this hear of it only once they tick it.
- **The person is asked to read the ticket.** This agent runs outside the sandbox. The trust core still starts only tickets the team wrote with nothing hidden. The run's page shows the whole task above the command, and the terminal names the ticket before Claude Code opens. Claude Code still asks before it acts.
- **Agents a project can't run aren't offered.** A project added from the console has no command of its own, so the page leaves out the agents that need one, and the server refuses them.
- No dependency was added.

**Trade-off:** the person still types a command, so this isn't development that runs by itself. A sandboxed agent with a model route is. And with one change under way at a time, a run nobody opens holds up the project's other marked tickets until it is opened, given up or a week old.

## 0069 Connect every service by going there, where it allows that

**Decided:** December 2026. Changes 0062. Jira, PagerDuty and Datadog have changed since: see 0116. Sentry has too: see 0117. So has Bitbucket: see 0118. Where people come back to, and where a sign-in waits for them: see 0119.

Only GitHub connected without a token. The owner asked that a person go to the service, allow Tollgate there and come back, with no token or key to copy. No other service makes an app on the spot, as GitHub does from a manifest. They have OAuth, where the vendor registers an app once and usually keeps a secret. Tollgate is open source and runs on people's own machines, so a secret in it would be no secret.

- **Where the service accepts an app without a secret, people sign in there**: GitLab, Linear and Azure DevOps with a code and PKCE, Sentry with a code the person allows there (its device flow). GitLab and Sentry work on a server of one's own too.
- **The app's ID is public.** Once Tollgate's owner has registered it with a service, the ID ships in `sign_in::BUILT_IN`. An operator can set their own with `TOLLGATE_*_APP_ID`. **None is registered yet**, so for now each Tollgate registers its own once: the panel opens the service's page, gives the name, the address to come back to and the permissions to copy, and asks for the ID. After that, connecting again asks for nothing.
- **What comes back decides nothing by itself.** The trust core's `connect::accept`, written for GitHub, decides here too: an answer counts only with the random value of a sign-in this person started, for this organization, within the hour, once. The attempt and its PKCE verifier stay in the server's session.
- **Access is renewed as it runs out**, under a lock, because these services replace the renewal token each time and two runs renewing at once would lose the connection. Both tokens are encrypted together. If the service ended the sign-in, the page says to connect again.
- **Jira, Bitbucket, PagerDuty and Datadog keep a token.** Jira and Bitbucket want a client secret, PagerDuty reviews an app before other accounts may use it and refuses `http://localhost`, and Datadog lets apps sign in only for AI tools. The dynamic registration some services offer is for AI tools too, and its tokens don't work on the API Tollgate uses. The panel opens the right page and says what to allow.
- **Every connection is tried before it is kept.** Tollgate asks the service who it is and what it reaches. A refused token is explained beside its field, and the connection that worked stays. The page shows whose connection it is and what it reaches. `tollgate:check-connections` asks each one again once a day, and one that stopped says why.
- **Every code host lists its repositories, and Tollgate looks inside them**, as it did only on GitHub. The guess at usual places is gone. Bitbucket no longer lists repositories across workspaces, so it asks for the workspace's name.
- Tested with stand-ins that answer as each service documents. **Not yet tried with the real services.** Two things the documents leave open: whether Azure DevOps takes these access tokens for Git itself, and personal Microsoft accounts, which its sign-in doesn't support.
- No dependency was added.

**Trade-off:** a signed-in connection can do what the person allowed, as that person. GitHub's app reaches only the repositories chosen; GitLab's `api` permission reaches everything the person does there. The panel names the permissions, and a token limited to one project still works.

See THREAT-MODEL.md, T38.

## 0070 Follow up on delivered pull requests

**Decided:** December 2026. Adds to 0066 and 0068.

Tollgate's part ended when it opened the pull request. If the host's own checks then failed, or a colleague asked for something on a line of the code, a person had to start over with a new run and a second pull request. The owner asked for the loop to go on from there, and to keep approving every change.

- **`automatic.follow_requests` turns it on**, combined as the other two are: off unless a level turns it on, and any level can say never. The rules the run started with and the ones in force now must both allow it. With it off, the host isn't even asked.
- **Every five minutes Tollgate reads each open request it delivered**: failed checks on the delivered commit, comments on lines of code and the words of reviews. The conversation below a request is people talking to each other, so it is left out. The next attempt starts from the same source, in the same person's name, and counts toward the attempts a change gets (0060).
- **Only the team's words reach the agent.** The trust core's `may_tell` holds comments by outsiders and bots, comments that hide text, and ones whose author the host doesn't place. GitHub and GitLab say who is a member. Azure DevOps and Bitbucket don't, so there a person's comment counts only in a private repository. The run's page shows what was held and why. What a failed check printed goes to the agent quoted, as output, and never to reviewers (0066).
- **It waits while other checks run and for five minutes after the last comment**, because reviews come in pieces. A comment an earlier attempt was told isn't told again.
- **The approved change goes to the same request, as one more commit.** The commit is the difference between the delivered change and the approved one, on top of the delivered commit, and is checked exactly as every delivery is. Since the commit below it was checked too, the branch holds what people approved. If someone added commits meanwhile, Tollgate stops instead of writing over them, both when it looks and again when it delivers. The branch is never forced.
- **The approval names the whole change, not the difference**, because that is what the request then holds.
- **The earlier run's outcome becomes `updated`**, so a request's end counts once, on the run whose change it held. Audits and proposals follow it there.
- **GitHub's app now asks to read Checks and Actions.** An app made before asks its owner to allow it on GitHub. Until then the run's page says that the checks can't be read, and comments still count. A fine-grained token can't be allowed to read checks at all, so with one Tollgate reads the jobs of GitHub Actions instead.
- Tested with stand-ins that answer as each host documents. On 2026-12-22 a comment on a real GitHub pull request led to a second attempt, and its approved change went to the same request. **Not yet tried:** a failed check on the real GitHub, and the other hosts. No dependency was added.

**Trade-off:** a check that fails for a reason outside the change costs an attempt. The limit on attempts keeps that small.

See THREAT-MODEL.md, T39.

## 0071 Show a change so that people read it

**Decided:** December 2026.

An approval is worth what its reader understood. The run's page showed Git's own text: hashes, headers, long lines cut off, far below the button that approves it. The owner found it very hard to read, even for a change of three files.

- **The page shows files, not a patch.** Code comes first, then tests, then text, then files tools write. Each has line numbers and its lines wrapped, with the words that changed marked. It sits right above the approval.
- **Reading never leaves anything out.** Lines are read by the counts in Git's headers, so a changed line that looks like a header can't end a file early. A line of the patch the page doesn't know is shown as it is. Files are folded when they are very large or written by tools, and then say how many lines they hold. What the change does besides its lines, such as making a file a program or a link, is said in words.
- **Characters that hide or reorder text are shown by their code**, because the change comes from an agent. The list follows the trust core's, with control characters added. This only shows them. It decides nothing.
- **Ticking a file as read stays in the browser**, for that exact change. It is a reading aid, not an approval, so it isn't recorded and nothing waits for it.
- **The patch itself is one click away**, and the approval still binds to its bytes.
- The reader is a small part of the frontend with its own tests, run by `npm test` with the tools already installed. It was compared with Git's counts for every commit of this repository. No dependency was added, so there is no colouring by language.

**Trade-off:** the page parses the patch itself, so a new kind of line in Git's output shows as plain text until the reader learns it.

## 0072 A review guide explains a change and counts for nothing

**Decided:** December 2026.

Readable lines (0071) still ask the reader to know the code. The owner asked for an agent that shows a change as a simple flow and as a performance flow.

- **An agent writes a guide:** a summary, the steps before and now with the changed ones marked, and what the change does to speed, place by place. The page draws it above the files, and each step leads to its line.
- **A guide is not a verdict.** Reviewers judge (0039); a guide only explains. It is left out of the score, the requirements, the candidate and the reviewers' verdicts, and a missing or failed one holds nothing up. The page says an agent wrote it and can be wrong.
- **The trust core reads it as strictly as a verdict,** and refuses anything out of format. The page shows characters that hide or reorder text by their code, as in the change itself.
- **By rule,** `{"review": {"guide": {"agent": "claude-code"}}}` has an agent write it in the sandbox, after the reviewers. It is stored and paid for like a reviewer, under the name `#guide`, which no reviewer can have. The nearest level that names one decides, since it can't loosen anything, and every level must still allow its agent.
- **With a person's own Claude plan** no rule is needed. After a run done with `tollgate:claude` passes its checks, the same terminal offers the guide, and `tollgate:guide <run>` writes it later. It is their plan and their decision, so nothing starts by itself. It stops at the same weekly limit as a run.
- **There, Claude can only read.** The change's own files could hold settings, hooks or instructions, so Claude Code starts with `--restricted --safe-mode --strict-mcp-config` and only its reading tools, in a private folder with the source and the change, without Tollgate's own variables. The folder is deleted afterwards.
- **A reviewer is told its name.** One called `security` or `speed` now looks for that first.

**Trade-off:** a wrong guide can mislead a reader who skips the lines. It stands above them, not in place of them.

## 0073 Show the checks other services run, and wait for the ones the rules name

**Decided:** December 2026. Changes 0011: a request may now open ready.

Most companies run other systems on every new pull request: CI, a security scanner, a code quality service. Tollgate only said when one had failed, and opened every request as a draft, which some of those services skip.

- **Every check is found and shown.** Tollgate reads what services reported on the delivered commit, every minute for two hours after a delivery and every half hour after that, and draws it on the run's page. This works on GitHub, GitLab, Azure DevOps and Bitbucket, with nothing to set up.
- **Rules can name checks that must pass:** `{"request": {"checks": ["security/snyk", "SonarCloud*"]}}`. Every level's names count, so a company names them once for all projects, and a level can only add. The trust core reads the names and decides.
- **Tollgate's own status waits for them.** It starts as waiting, and passes or fails with them, so a code host only has to require `tollgate`. Tollgate still doesn't merge, and the code host's own rules still apply.
- **Only a pass is a pass.** Skipped, stopped, neutral and never reported all leave it waiting, and so does a host that doesn't answer or lists more checks than are read. The names in the run's rules count, not later ones.
- **The approval doesn't change.** It binds the change, before any of this runs. Each change in how the named checks stand goes in the journal with their results. A failed check goes back to the agent where the rules follow up on requests (0070), and that attempt needs its own approval.
- **A request opens ready or as a draft.** Any level's draft wins. When no level says, it opens ready for one person working alone, who just approved it, and as a draft in a team, as before.

**Trade-off:** a check is known only by its name, so whoever may report checks to the repository can report one under a named service's name. A code host that can tie a required check to one app does that better. Two hours after the delivery, a check that runs again can take half an hour to show.

## 0074 Say which projects use a changed one, and leave the next run to a person

**Decided:** December 2026.

Projects depend on each other, for one person as much as for a company: a site calls an API, services share a package. A change that is right in one can break another, and nothing said so to the person approving it.

- **People draw the links.** Whoever may propose rules says which project uses which, and for what, on the Projects page. A link stays inside one organization. Nothing is guessed from the code, because a wrong guess would look like a fact.
- **The page draws them as a map**, with what is used on the left and what uses it on the right. Projects may use each other in a circle; the map cuts it where it closes.
- **A change names the projects that use the changed one**, on its run's page. The guide's writer (0072) is told their names and what they use this one for, and says what the change may mean for each. It can't see their code, so it says "may". When nobody asked it about a project, the page doesn't say there is nothing to change.
- **A person starts the run that follows.** One click opens the start page with a task written from the change, for them to read and edit. It is an ordinary run: the other project's own rules, checks and approval apply.
- **Links decide nothing.** They add no approval and lift none, and no run starts because of one.

**Trade-off:** links people don't keep up to date go stale. Changes to several projects are approved one at a time (0075).

## 0075 Changes to several projects merge in order, not at once

**Decided:** December 2026. Goes on from 0073 and 0074.

A change to an API and the one to the site that calls it belong together. The plan was to approve and deliver such changes as one set. But a code host merges one repository at a time, and Tollgate doesn't merge at all (0011), so a set delivered "at once" would only look safe: what breaks things is the order they merge in.

- **A change can follow another.** A run started from a change to a project this one uses waits for that change, unless the person starting it unticks that. It can start as soon as the first change waits for approval, so people can read both before approving either.
- **Tollgate's own status keeps the order.** On the follower's request it passes only once the other change merged, beside the checks the rules name (0073). A code host that requires `tollgate` then can't merge them the wrong way round. The trust core decides.
- **A change is all its attempts.** If the first one is sent back or tried again, the follower waits for the attempt that merges. If none can merge any more, the follower's status fails and says why.
- **A person can let go.** Whoever may approve the follower can have it stop waiting, and the journal says who did.
- **Each change is still approved by itself**, under its own project's rules. There is no button that approves them all.
- **The run's page draws the set** in merge order. The other project's name stays inside Tollgate: requests and statuses give only the run's number, because the follower's repository may be public. The task Tollgate writes names it below its first line, which becomes the request's title.

**Trade-off:** where a code host doesn't require `tollgate`, the order is only shown. Merges are looked for every fifteen minutes, so the follower can wait that long, and only for 90 days after a delivery. A change handed over as a patch counts as merged once delivered, since there is no request to look at.

## 0076 An agent studies how projects are built, and a person decides on each suggestion

**Decided:** December 2026.

The owner asked for an agent that learns the system and suggests better structure for the projects. Improvements (0041) answer what goes wrong in production; nothing looked at how the code is arranged, or at several projects together.

- **A study reads the projects together,** each at its default branch, in a private folder that is deleted afterwards. The person picks which. Problems between projects show only that way.
- **It runs on the person's own Claude plan,** through the same read-only door as a guide (0072): `--restricted --safe-mode`, reading tools only, without Tollgate's variables, and it stops at the same weekly limit. A person asks for it on the Structure page and runs `tollgate:study`. It needs the rule that lets Claude Code on a person's computer work on each project, checked again when it starts.
- **It says what it saw before what it suggests:** each project's parts and which use which, drawn as a map, then at most twelve changes with a reason, the places and a size. An empty list is a good answer.
- **It learns from decisions, not from a memory of its own.** Each study is told the links people drew and what became of earlier suggestions: turned down and why, being worked on, merged. People can read all of it on the page.
- **A suggestion is a task, not a run.** One click opens the start page with the task written. A person reads, edits and starts it, and it is an ordinary run under that project's rules, checks and approval. Nothing is started, scheduled or approved by a study.
- **The trust core reads the answer** (`structure::Structure`), refuses anything out of format and any project the agent wasn't given. Files that aren't there are left out.

**Trade-off:** where rules keep code in the sandbox there is no study yet. Running it there, named by a rule as reviewers are, is left for later. A study is an opinion: the page says an agent wrote it and can be wrong.

## 0077 A study in the sandbox is a run that analyzes, under the rules of every project it reads

**Decided:** December 2026.

Studies (0076) worked only where rules let code onto a person's computer. Organizations that keep it in the sandbox had none.

- **The rules name the agent,** in `study`, as they name the one that writes guides. The nearest level that names one decides. Naming none means no study in the sandbox.
- **It is an ordinary analyze run.** It gets the budget, the model gateway, the sandbox, workers, the journal and the read-only tree of any other run, and changing a file ends it. Nothing new had to be trusted. Its source is sealed as one tree with a folder for each project.
- **Every project's rules hold for the whole run,** since one agent reads them all at once. Agents, models and sandboxes are only those every project allows, and the lowest budget and data class count. Each project's rule versions are kept with the study and read again wherever the run's rules are. Projects that name different agents aren't read together.
- **It is a run of the most sensitive project,** so a model route or worker that may not see that one sees none of them. It gets no services.
- **One at a time for each person,** in each organization.

**Trade-off:** a study of many projects can be refused because of one strict project. The page says so, and a person can leave that one out.

## 0078 A suggestion that needs protected files is for a person

**Decided:** December 2026.

The first study with the real Claude Code suggested a sound change to files the project's rules keep from agents. A run started from it could only have been rejected.

- **The agent is told each project's limits:** the protected patterns, and the only writable ones where a level names some. It is asked for changes that leave protected files alone, and may still suggest one that needs them if it matters.
- **A suggestion's places are the files it would edit,** no longer just where the problem shows.
- **The trust core judges each place** with the same `EffectiveScope::denial` a run's change is checked by, against the rules in force when the page is shown, so a changed rule counts at once. If any place is refused, the page says a person has to make the change, and no run starts from the suggestion.

This guards nothing: a run's own scope check still decides, whatever a suggestion says. It only saves people a run that can't end well.

## 0079 A project can be changed, and is removed without losing its history

**Decided:** December 2026.

A project was fixed when it was added, including its image, so a new agent version meant a second project. Nothing could be removed.

- **Its name, branch and image change on the Projects page,** and these and its data class with `tollgate:change-project`. Its source doesn't: another repository is another project. Whoever may propose rules may change it, by the same rule in the trust core that lets them add one (0060).
- **A run keeps what it started with.** The image is copied onto the run, so a change never swaps the image under a run at work, and the evidence stays true. The branch can't change while changes are open, because their requests go to the old one.
- **Removing hides it.** It leaves every list where work could start, and its history stays: runs, journals, evidence, metrics and outside checks. It can be brought back. It is refused while a run is queued, at work or waiting for approval.
- **Each change is in the organization's journal,** with what it was before.

**Trade-off:** nothing is ever deleted, so a removed project's name stays taken. An audit needs the history more than a person needs the name.

## 0080 A person can stop a run at any time

**Decided:** December 2026.

Only a run on a person's own computer could be given up. One in the sandbox went on until it finished or reached its time limit, spending all the while.

- **Whoever started a run may stop it, and so may anyone who may decline its change,** from its page. An API token can't. It covers a run that is queued or at work. One that waits for approval is declined instead, with a reason, and an approved one is already being delivered.
- **It ends at once.** The status changes first, by a condition only one of two decisions can meet, then the budget settles. The gateway knows no token of a settled run, so its agent can't spend another cent even before it is killed.
- **The machine at work finds out by itself.** Whichever process holds the sandbox reads the run again every two seconds and asks the trust core's `Stop`, which kills the container or hosted sandbox and refuses to start another. A worker asks the control plane about its job every three seconds, and only "you no longer hold this job" stops it: a control plane it can't reach stops nothing.
- **Nothing brings it back.** Every stage looks whether its run ended before it starts and before it records anything, and no ending replaces another.
- **It is its own status, `stopped`,** not a failure. Nobody is told that a run failed, and it is never tried again by itself. Giving up a run on a person's own computer is the same act now.

**Trade-off:** what the agent did so far is thrown away. Services starting for a run can hold its container for up to a minute and a half after the stop, though the run itself has ended.

## 0081 On Linux, the way to the gateway goes through a listener for the run's relay alone

**Decided:** December 2026.

`serve` listens on 127.0.0.1. Docker Desktop passes a container's connection to `host.docker.internal` on to it. Docker Engine on Linux doesn't: there the name means the bridge's address, where nothing listens. Agents that call their model through the gateway could reach it only if someone opened the server to every network.

- **Tollgate listens on the bridge's address itself,** on a free port, for as long as one run's relay lives, and passes connections on to its own port on loopback. It takes connections from that relay's address alone and closes any other at once. Nothing has to be configured, and the console stays on loopback.
- **It steps aside** where the bridge isn't an address of this machine, as with Docker Desktop, and where a server already answers there, so a deployment opened with a firewall rule for its port stays as it was.
- **The way is tried before the agent starts.** If nothing answers, the run ends and says so, instead of an agent failing on its model after minutes.
- **A release proves it.** The sandbox's tests run on Linux, on both architectures, before the images are published.

**Trade-off:** a firewall that blocks containers from the host blocks this too, and has to let Docker's bridge in. Rootless Docker's bridge is in a network of its own, so `TOLLGATE_GATEWAY_HOST` still has to be set there.

## 0082 A later attempt is shown against the last one, and in doubt a line is new

**Decided:** December 2026.

Sending a change back meant reading all of it again, and an AI reviewer's findings named a file and line somewhere else on the page.

- **Two attempts can be compared exactly,** because every attempt starts from the same sealed source. The page compares this attempt with the last one that made a change, in the browser, from the two stored patches.
- **A file is "the same" only if Git wrote the very same change for it,** which names the hash of the result. Such files are folded, and keep the tick of someone who read them in the attempt before. A tick was never an approval.
- **A line counts as known only if the last attempt changed it in the same place.** Moved, repeated or unclear lines are marked new, so the marks can show too much and never too little. Lines the last attempt had and this one doesn't are counted, and files it no longer changes are named.
- **The whole change stays one click away and is what is approved.** Showing only what's new is a choice the reader makes, never the start.
- **A finding stands at its line** and its place in the list leads there. It still only adds points and approvals.

**Trade-off:** a comparison with an attempt from another source, such as a new run for the same ticket, isn't made.

## 0083 Both limits of a Claude plan are watched, and their person is told

**Decided:** December 2026.

Tollgate read the weekly limit of a person's Claude plan and not the one for each five hours, which people meet far more often. Nothing said that a limit was reached or had reset.

- **Both are read** from what Claude Code gives its status line, each on its own, since either may be missing. A person can set a share of each at which Claude Code stops. The trust core decides, by the same rule for both.
- **Only a share a person set stops Claude Code.** A plan that is used up is told and stops nobody: Claude Code decides that itself, and some plans go on past the limit for money.
- **They are told once when a limit is reached and once when it has reset,** with the runs that wait for their Claude Code. If the other limit is still reached, they are told that instead. Whoever raises their share is told nothing later.
- **Nobody else hears about it.** How much of a plan is used is its owner's to know, so these two messages never go to a shared channel or a webhook.
- **`serve` looks every minute** for limits that have reset. After the computer slept, it says so when it wakes.

**Trade-off:** the figures are as old as Claude Code's last answer in a run, so use elsewhere shows only after the next one. The ChatGPT plan has its own weekly limit, counted over the last seven days, which has no moment it resets, so nothing is said about it.

## 0084 Each model key goes only to the servers named for it

**Decided:** December 2026.

A model route names the variable its key is in and the address its calls go to. A chief engineer sets both in the browser, while the environment they point into belongs to whoever runs the server. Those can be two people.

- **Whoever runs the server says which variables hold a model key, and which servers each goes to.** The usual three (`ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `GEMINI_API_KEY`) go to their own providers without any setup. Others are `NAME=server` pairs in `TOLLGATE_MODEL_KEY_HOSTS`.
- **A route picks among those pairs.** The Models page lists them, with the server each key goes to and whether it is set, and never its value.
- **Tollgate's own secrets are never model keys,** even if someone names one in that list.
- **The trust core decides (`model_key`),** when a route is saved and again before each call, so a route saved earlier or changed in the database follows the same rule. A run isn't routed to a route whose key may not be used, and is told why.
- **An address must read the same to every client:** `https://`, a plain server name, perhaps a port and a path. Calls that carry a key follow no redirects.
- **An entry that can't be read is dropped without a word in the log,** since it may be a key pasted in the wrong place.

**Trade-off:** a route with a key of another name, or with its own address, needs one more line in `.env` and a restart. The page gives the line.

## 0085 The owner's own Claude Code prepares their projects, and Tollgate tries the result

**Decided:** December 2026.

Adding a project needs answers that file names don't give: which branch changes go to, which checks are quick enough, what packages and services those need, what a merge sets off, and which project to start with. Tried on four real repositories of one company, the reading of file names (0060) recognized one as another language, had nothing to say about a second, and gave a check that couldn't pass for a third. The owner suggested a skill that people add to their own Claude Code.

- **The skill is a page of instructions,** `skills/add-to-tollgate/SKILL.md`. One click on the Projects page saves it with the person's own skills, with this Tollgate's command in it. Only the person can start it, by typing `/add-to-tollgate`. It asks for no tools in advance, so Claude Code asks for permission as it always does.
- **It reads and asks, and changes nothing in the projects.** It reads the CI workflows first, since they already work on a clean machine. It never opens secrets, and asks at most three questions that no file can answer.
- **It hands Tollgate a file with `tollgate:suggest-projects`.** The file is read strictly: an unknown field, a hidden character or a second line where one belongs is refused.
- **Tollgate tries the checks itself,** in the sandbox and beside the services runs will have, on the branch as it is. They must pass. It then breaks every file an agent may change and runs them again, and at least one must fail: checks that all pass on broken code would let any change through. The trust core decides which files those are and breaks them (`verify::pass_on_broken_code`). A single check that doesn't notice is shown as such and allowed, since a search for leaked keys never would. An empty folder was tried first and dropped: `node --test 'test/*.test.js'` passes there, though it is a good check.
- **The image is built from the committed files alone,** so nothing Git ignores, such as a `.env`, can end up in it.
- **Nothing is added until the owner reads it and adds it,** in their browser session. The page shows every command, path and service, and what the person sends stands for exactly what they read. If it changed meanwhile, they read it again. A project whose checks haven't passed can't be added this way.
- **The page shows it rather than tells it.** The projects stand on a road in the order to start with, and each shows how far its try has got while it runs. A simulator plays on the map of a run what this project's rules and checks would do with a good change, a broken one, one to a protected path and one to a sensitive path. It uses what the try found, so it also shows broken code reaching the owner when no check notices it.
- **Claude Code helps at each step, not only the first.** Each project has ready words to copy, such as `/add-to-tollgate fix shop-web`. The skill then reads what Tollgate has with `tollgate:suggest-projects --show`, changes it and hands it in again, where it keeps its place in the order. It still can't add anything.
- **It follows the rule for adding projects** (0060): only someone alone, on a Tollgate where nobody else has an account.
- **Changes go to the code host the clone's remote names,** if it is connected, or stay in the folder. A sign-in inside the remote's address is dropped before anything is shown or stored.
- **Projects that use each other are linked** as soon as both are added.
- No dependency was added.

**Trade-off:** a team still adds projects on the command line, and the skill needs Claude Code on the computer Tollgate runs on. Remotes on a company's own GitHub or GitLab server aren't recognized yet, so those projects are added by hand.

See THREAT-MODEL.md, T47.

## 0086 The owner's own Claude Code helps on every page

**Decided:** December 2026.

The setup helper (0061) knows how Tollgate is set up and nothing of what it did, and its chat needs an API key or a ChatGPT plan. The owner has a Claude plan, which other products may not use, and wants an AI at every step: the rules, a task, a change, what to do next. Preparing projects (0085) showed that their own Claude Code can do it, if Tollgate gives it something to read and a way to answer.

- **The person starts it, in their own Claude Code.** A page gives them the line to paste. Tollgate never starts Claude Code or uses its sign-in.
- **Every page has its own questions.** They depend on the page and on where a run stands. A question names a run by its number, and never holds a title or other text that someone else wrote.
- **Two commands and a page of instructions.** `tollgate:see` reads and `tollgate:fill` hands in one answer with at most one form. The skill, `skills/tollgate/SKILL.md`, says how to use them. It is added with the same click as the first one, and only the person can start it.
- **What others wrote is quoted by the trust core.** Tollgate's facts come as JSON. Below them, a ticket, a diff or what a check printed stands with a mark before every line, its secrets hidden and its invisible characters shown, so none of it passes for Tollgate's own word.
- **An answer goes through the checks the chat's goes through.** One thing is stricter: Tollgate doesn't know what the person wrote in Claude Code, so an address or a folder is always left for them to type.
- **One more form: the notes a change is sent back with,** while it waits for approval and has an attempt left.
- **It can't approve.** No command does, and it isn't shown the code that approving takes.
- **The rules decide what it reads.** A project whose rules keep Claude Code on a person's computer from its code is only listed. Its runs, titles and changes stay out.
- **The page shows how far it is:** the question copied, what Claude Code is reading, then the answer with a mark that says who wrote it.
- **It follows the rule for adding projects** (0060): someone alone, on a Tollgate where nobody else has an account.
- No dependency was added.

**Trade-off:** the person moves between the page and Claude Code, and pastes one line. A team has only the chat for now, since a command on the server can't tell who is asking.

See THREAT-MODEL.md, T48.

## 0087 Links to other repositories stay out of the copy, and no change touches them

**Decided:** December 2026. Changes 0006, which refused such repositories.

A commit can hold a link to a commit of another repository: a submodule or, more often than one would think, a work tree or a clone that `git add .` picked up by accident. Tollgate refused the whole repository for one such entry, and the first company project tried with it had three. A link holds no files, only a commit's name. A checkout without submodules leaves an empty folder there, and so do most build servers.

- **The seal leaves them out and names them.** The sealed copy has no files at those paths. `Seal::submodules` lists them, because a scan of files on disk can never show them.
- **The scope check takes the whole seal,** so no caller can check a change and forget the links. A file at a link, inside it or in place of a folder above it breaks the rules, with names compared the way macOS and Windows compare them. So does any change to `.gitmodules` while there are links, since it says where they lead. Building a patch refuses the same again.
- **They are bound to the approval already.** The candidate names the base commit, and the commit names the links. No hash changes.
- **Delivery keeps them.** Every code host is sent only the files that changed, on top of the base commit, and a local project gets a patch.
- **Nothing is fetched from where they lead.** That would be code from an address the repository chose, which nobody sealed.
- **A project shows them before it is added,** and every run says what its copy leaves out, as do its journal and its evidence. If no `.gitmodules` says where they lead, they are probably an accident, and the page has the command that takes them off the branch.
- **The agent is told,** by name, that those files are missing on purpose and nothing may be put there.
- No rule loosens this.

**Trade-off:** a project whose checks need a submodule's files can't be checked, and an agent can't move a submodule to a newer commit. A person does that.

See THREAT-MODEL.md, T49.

## 0088 A team of agents shares one task, and a person approves one change

**Decided:** December 2026.

One agent works through a big task alone and in order. The change it makes is as big as the task, and one mistake late in it costs the whole attempt. Microsoft's agensh gives such a task to several agents, each in a place of its own, and joins what they made. Tollgate can do that without a second way to approve, because everything after the agent looks at one tree and one patch.

- **A team is one run whose agent step is several agents.** The seal, the scope check, the required checks, the reviewers, the approval and the delivery are the ones every run has. A person approves one change, bound to one candidate.
- **A lead plans first.** It is the run's own agent, asked to read the code and change nothing. It answers with a plan: a few parts, each with a title, a task, the paths it may write and a step. Parts of one step work at the same time. Each later step starts from what the earlier ones made together.
- **The trust core reads the plan** (`team::Plan`), as strictly as a study. A part's path is a file, a folder or everything, never another pattern, so whether two parts could write the same file is a yes or a no and not a guess. Two parts of one step never may. Names count as the same the way macOS and Windows compare them.
- **A person starts it.** The run waits with the plan drawn on its page. They change it, start it, or have one agent do it all. Whoever wants it to go on alone says so when they start the run. The plan decides who does what and never what is allowed, so starting one is no approval.
- **Every part is a run of its own,** with its own sandbox, budget, journal and page, under the rules of the task's run and narrowed further to the part's paths. What lies outside them is mounted read-only. A part ends after its scope check. It is never checked, approved or delivered by itself.
- **The trust core joins them** (`team::join`). It applies each part's patch to the tree the step started from, refuses a path a part doesn't own and a path two parts changed, copies exactly those changes over, and scans the result. The joined tree must be the one those changes add up to. Nothing is merged line by line, so nothing is ever merged wrongly.
- **Then the whole change is checked like one agent's:** against the full scope, with the limit on changed files, and by every required check. That the parts passed on their own counts for nothing.
- **When a part fails, the team stops** and says which one and why. The others are called off.
- **When the checks fail, or a person sends the change back, one agent goes on from the joined change.** It finds it in its copy, since a big change is more than a task can quote. What it hands back is compared with the original source, like every change.
- **On a person's own Claude plan, the team works from one command.** `tollgate:claude` has their Claude Code plan, shows the plan, and then works on the parts of a step at the same time, each in a folder of its own. Nobody sits beside those, so they may read and edit files there and run no command at all. The checks run where they always do. With nobody at the terminal to ask, the plan goes on waiting. One terminal at a time works on a team.
- **A team can be cut short anywhere.** A workflow step runs again if the server went away before it was recorded, so opening and joining a step go on with what is there, and one part of a plan is one run in the database. A stop may come while parts are being made, so whoever makes them looks again afterwards and ends what the stop missed. With a queue worker the run rests a second around each step, because one queue job has an hour.
- **The rules say how many agents may share a task** (`team_size`). The lowest level wins, 1 turns teams off, and with no rule it is 4. The most is 8. A rule that isn't there changes no fingerprint.
- **An AI on the page may suggest a team** when it fills in a run's form (0061, 0086). The person reads the form and starts the run.
- **On workers,** the checks and the reviewers never run on a machine that ran any of the team's agents.
- No dependency was added.

**Trade-off:** a team costs more than one agent, up to a run's budget for each part and one for the lead. A part can't fix a file it doesn't own: it says what is missing, and a later part or the next attempt does it.

See THREAT-MODEL.md, T50.

## 0089 One agent writes the tests, another writes the code

**Decided:** December 2026.

An agent that writes both the code and its tests grades its own work. Protected test paths (T5) stop it from changing the tests there are, but then nobody writes new ones. Microsoft's agensh keeps the two apart with a role for each, by instruction. Tollgate can hold them apart by rule.

- **A run may have a test writer.** It is a second agent that works before the code does. It reads the task and the source, and writes only tests. Whoever writes the code then finds the tests in their copy, read-only, and has to make them pass. A person approves one change with both in it.
- **The trust core keeps them apart** (`test_writer::TestPlaces`). The test writer may change only the places for tests. Everyone who writes code may change none of them, not even to add a file, in any letter case. Both sides are narrower than the run's rules. The join takes from each side only what is its own (`team::join`).
- **The rules say where tests are** (`tests.paths`). Those places are then kept from every agent in every run, with or without a test writer, just as if they were protected. Every level's list holds: a coder is kept off all of them, and a test writer needs a place on every list. When no level says, the usual places count (`tests/**`, `*.test.*` and so on), and only in a run with a test writer.
- **A protected path stays protected, from the test writer too.** Tollgate suggests protecting the tests of every project it adds, so there a test writer has nowhere to write until a chief engineer moves the pattern from the protected paths to the places for tests. That is a new rule version, approved like any other. Until then the run doesn't start and says so.
- **The rules can ask for a test writer in every run** (`tests.always`), also in the ones Tollgate starts by itself. Any level asking wins.
- **The tests are tried before the code is there.** While the coder works, the required checks run once on the source with only the new tests, in a sandbox of their own. A check that fails there and passes on the whole change shows that the tests ask for something the code didn't do. When all of them pass already, the page says that the tests prove nothing about this change. Neither stops the run: tests for a refactoring should pass before it, too.
- **The test writer never sees the code it tests.** It works on the source as it was, and is never told what a failed check printed, since the code has a hand in that. It is told the task, a person's notes, and which commands will run its tests.
- **When the checks fail,** the next attempt keeps the tests as they are, and only the code is worked on again. **When a person sends the change back,** the test writer reads the notes first, and then the coder. A coder who thinks a test is wrong can only say so. What it says is shown to the person who decides.
- **It is built on the team** (0088). A test writer and one coder are a team of two with a plan nobody has to write, so there is no lead and no waiting. In a bigger team the test writer goes before the lead's parts, and the lead can't give a part any tests.
- **It doesn't count in `team_size`.** That rule is about sharing the work, and this is a check on it.
- **On a person's own Claude plan** the test writer works by itself in its folder, where it can run nothing, and the person then sits beside the coder as in any run. **On workers** the try without the code is a job like the checks, for a machine that ran none of the agents. If nobody takes it in time, the run goes on without it.
- **A regression test proposed from an error** (0041) is written by an agent that writes only tests, so its paths may be places for tests.
- No dependency was added. A rule that isn't there changes no fingerprint.

**Trade-off:** it costs a second agent and one more run of the checks. Tests that live inside a source file, such as a Rust module's own, are the coder's. A challenger (0057) is not drawn for these runs, since two agents made the change. The same agent and model write both sides for now, so they may share a blind spot, but not a file.

See THREAT-MODEL.md, T51.

## 0090 One project switcher that every page follows

**Decided:** December 2026.

With several projects, the lists mixed them all and named the project in small print. Runs had no filter, Metrics had one of its own, and no page was about one project. A person has to see at once where they are, and which project needs them.

- **One choice, for every page.** A switcher at the top of the menu narrows the dashboard, Runs, Proposals, Structure, Autopilot, Rules and Metrics to one project, or shows them all. It is there from the second project on.
- **The choice is in the page's address** (`?project=4`), so a link shows a colleague the same page and two tabs can show two projects. The session remembers it for pages opened without one. A page that refreshes itself changes nothing there, or a tab in the background would switch the others.
- **It narrows and never permits.** The server filters among the projects the person may see anyway. An address that names any other project, a removed one or none at all, shows every project and says so in the same words, so it tells nothing about what exists. No policy, rule or approval reads the choice.
- **The server filters, not the page.** Runs lists the newest hundred. Filtering those in the browser would hide a quiet project's runs behind a busy one's.
- **Nothing that needs a person is hidden.** The switcher counts, for each project, what waits for the person who reads it: the same list as on their dashboard, by the same checks. One number means one thing everywhere, so a card, the switcher and the page behind them never disagree. While one project is chosen, a mark on the switcher and a line on the dashboard and on Runs name the others where something waits.
- **Pages that aren't about one project say so** (Models, Integrations, Notifications, Exports, Projects, the person's accounts) and keep the choice for the next page.
- **Rules show every level that holds for the project**: the organization's, its team's and its own. Leaving the organization's out would make a project look freer than it is.
- **Each project has a mark**, two letters and a color, the same for everyone in the organization and on every list. It is worked out from the projects in the order they were added, removed ones too, so adding or removing one changes no other's. The letters and the name carry the meaning, never the color alone. Amber and red stay for what waits and what went wrong.
- **One project's dashboard is its home**: its repository, the projects it works with and its rules come first, then the same cards as before for it alone. A separate page would show the same things twice.
- **Metrics lost its own picker.** Two filters on one page would leave open which one a number follows. The scorecards of one project are now the page narrowed to it.
- **Pinned projects are kept in the browser**, like the menu's width. They are a convenience of one screen.

**Trade-off:** every page now works out what waits for the person, which costs a check for each entry. It looks at about fifty of each kind, as the dashboard does (0063). When more than that waits, each project gives its newest ones, so a busy project never hides a quiet one, and a number that may be too small carries a plus: `50+`.

## 0091 Runs leave short lessons, and a person keeps them

**Decided:** December 2026.

Every run starts knowing nothing of the ones before it, so agents find out the same things again: a command that has to run first, a setting the tests need, a place that looks right and isn't. Microsoft's agensh has its agents write down what they learned for the next ones. It is worth having, and worth attacking: a ticket or a file that talks one agent into a bad lesson would mislead every later one.

- **An agent may end with a few lessons.** It is asked only in a run that makes a checked change, and told that leaving none is right. At most three from one agent and five from a run, each a sentence or two of up to 300 characters, about one file or folder if it likes.
- **A lesson counts only with its change** (`lesson::proven`). The required checks passed, people approved it and it was delivered. If its request is closed without merging or the change is reverted, it doesn't count, and one kept earlier says so on its page.
- **A person keeps each one.** Whoever may approve the project's changes keeps it, rewords it or dismisses it, in the browser. API tokens can't, and neither can Ask AI, which may only word one in the form. What was decided about once isn't asked again. Nothing waits for these decisions: a lesson nobody reads is told to nobody.
- **The next agent is told the kept ones below its task, as advice** (`lesson::brief`). The words around them are the trust core's, and say that the task, the rules and the checks go first. Lessons change no rule, path, check, reviewer or approval, and no code reads them for one. Agents that review a change aren't told them, so a bad lesson can't reach both the one who writes and the one who checks.
- **They stay in their project.** Another project's agents aren't told them, in the same organization either. At most 20 are kept, since every agent reads them all. The next one needs another retired.
- **The trust core reads what an agent left** (`lesson::Left`). A secret, a web address, characters nobody can see or a path outside the repository are refused, each lesson by itself. The journal says why and never quotes it. The same reading holds for what a person writes.
- **Each run keeps what it was told.** The run holds the text as it was then, and its journal the numbers and a hash. So a later edit changes no record, and both pages can name the runs that were told a lesson.
- **A later run may say that a lesson no longer holds.** Once its change is delivered too, the lesson is marked for a person, who confirms, rewords or retires it. By itself that changes nothing, or one agent could take away what protects the next.
- **In a team,** the lead, every part and the test writer are told the same, and what they leave belongs to the team's run. **On a person's own computer** Claude Code talks with the person, so it leaves its lessons in a file, `.tollgate-lessons.json`. Tollgate reads the file and takes it out of the change, unless the project has a file of that name itself.
- **On, unless the rules turn it off** (`lessons: false` at any level). A rule that isn't there changes no fingerprint.
- **The page counts, and claims nothing.** It shows how many first attempts passed their checks with lessons and without. The tasks weren't the same, so it says that this is no proof.

No dependency was added.

**Trade-off:** each kept lesson makes every later task a little longer, and keeping them takes a person's minute. Lessons that a model kept by itself would need no one, but then words planted in one ticket could reach every run after it.

See THREAT-MODEL.md, T52.

## 0092 Integrations show what is connected first, and what stops without it

**Decided:** December 2026. Changes 0047 and 0062.

Every service had the same tile, and a connected one differed by a pale label. The owner couldn't tell which services were connected, nor find Disconnect, a grey word among other links. The question it asked said that "projects there stop working", and not which.

- **Two groups instead of one list.** Connected services come first, each on a wide card. The others are dashed tiles with grey logos. The words Connected, Stopped working and Not connected say it too, never the color alone.
- **One that stopped comes first**, and isn't counted among the connected ones.
- **Each connection names the projects that use it**: for their code, for the marked tickets that start their runs, or for the production signals that lead to proposals. It names the repository the rules are read from as well. The server works this out from what is set up, not from past runs.
- **Disconnect is a button, and asks first.** The question lists what stops, by project, and what stays. Keeping the connection is the choice already selected.

No dependency was added.

## 0093 Several accounts on one code host, and each project names its own

**Decided:** December 2026. Changes 0062 and 0092.

An organization had one connection to each service, so connecting a second GitHub account took the first one's place, and its projects stopped. One person has their own repositories under one account and their company's under another, and a company has several organizations on GitHub.

- **Code hosts can be connected once for each account**: GitHub, GitLab, Azure DevOps and Bitbucket. A new account joins the others and never replaces one. Jira, Linear, Sentry, PagerDuty and Datadog stay connected once, which a database index holds, since a project names their things without saying whose.
- **Each project names its account**, and so does the repository the rules are read from. Runs, deliveries, merges, audits, follow-ups and status reports all go through that one. Until now the connection was found by its service, which is a guess as soon as there are two.
- **There is no fallback.** A project without an account starts no run and delivers nothing, and says so. Trying the next account would send code out under a name nobody chose.
- **The trust core says what an account carries** (`connect::carries`): repositories of its own organization here, on its own host, and for a GitHub App only those of the account it was made on. It is asked every time a connection is used, so a wrong row in the database carries nothing.
- **The same account renews its connection, and another one doesn't.** Signing in again as an account that is connected renews it in place, with its projects. A token pasted for one is refused when it belongs to another, until the person says that the projects should move to it. A pasted token of an account that is connected already is sent to that account's card: two tokens of one login may reach different repositories.
- **An app doesn't take the place of a token that carries more.** A token reaches what its owner was let into, and an app only its own account's repositories. If a project would stop, nothing changes and the message names it.
- **The same name on another server is another account**, and the pages name the server. The path of a repository doesn't say which server it is on, so where two could own it, Tollgate asks. Neither does a path on Azure DevOps say whose it is: it starts with a project, which any organization can have.
- **A new project is picked from an account.** Where only a repository's name is known, such as from the console or from Claude Code, the account that owns it is taken. When none does and there are several, Tollgate asks and never picks.
- **A ticket is read with the account that owns its repository**, else with the project's own.
- **Projects whose account was disconnected wait for one.** They take up a new connection by themselves if it is on the same server and owns their repository, or is the only one on that host. The message names them. Otherwise the Integrations page lists them, with a button to choose.
- **Moving a project to another account** takes a chief engineer in a browser session, and an account that can read the repository. The journal keeps both names, here and wherever else an account changes, also for the repository the rules are read from.

No dependency was added.

**Trade-off:** disconnecting an account and connecting another no longer moves every project by itself. Someone chooses, once for each project that the new account doesn't own.

See THREAT-MODEL.md, T53.

## 0094 A run can start in the terminal

**Decided:** December 2026. Adds to 0059.

Someone who works with their own Claude Code typed `tollgate:claude` and read that no run was waiting. To go on they had to open the browser, find the form, choose the agent, start, and come back to the same command.

- **With no run waiting, the command asks for the project and the task and starts one.** It offers the projects its person may start runs on and whose rules let people use their own Claude Code, the last one used first, and doesn't ask when there is only one. The run then goes through the same function as one from the New run page, so the rules, the checks and the journal are the same. A run that waits is still opened first.
- **It asks nothing more.** Another branch, a team, tests first or a ticket stay on the page, whose link it prints. Rules that ask for a test writer still get one.
- **Nothing is approved in the terminal.** The change waits for a person in the browser, as before.
- **It never guesses who is there.** With one account on this Tollgate it is that person's run. With more, they say so with `--as` and their email address, as `tollgate:run` already asks. Like every Tollgate command it trusts whoever can run Tollgate on that computer, but a wrong guess would record a run under someone who didn't ask for it, and could let its real author approve it. With `--as`, only that person's runs are opened.
- **Hidden text is shown before the run starts**, with the trust core's `ticket::inspect`, as on the page. It has to be confirmed and is left out.
- **It says why the code isn't ready.** A step that fails is tried again after a while, which would leave someone at a terminal waiting for minutes. The command gives the reason of the first failure and the run's page. A branch that isn't there is now named; before, the message was only that a Git command had failed.
- **The task has an input box of its own.** The console library's prompt reads one key at a time and gives the terminal back in between, where it keeps at most 1,024 bytes of a line. When we pasted a long paragraph the rest of it was lost without a word, and every character drew the whole text again. The box keeps the terminal until the task is sent, takes a paste in one piece, shows a long one as its number of lines, drops control characters, and puts the terminal back as it was. It uses the system's `stty`, and the library's prompt where there is no terminal, such as in tests.

No dependency was added.

## 0095 A role with a say takes two people

**Decided:** December 2026. Adds to 0035 and 0066.

People were added with the setup page, a console command or single sign-on. Nobody could be invited, given another role or removed in the browser. And as soon as they could be, one chief engineer could make up the second person that rules and changes need.

- **Whoever is in charge does it on the People page:** invite someone, change a role, remove them. A picture beside each role shows what it may do.
- **Giving someone a say takes two people**, once an organization isn't one person's own: someone else who approves rules has to agree. A say is approving changes, approving rules, or being in charge. The core decides it (`people::need_for`). Viewers and auditors take one person, and so does taking a say away, which has to be quick.
- **A name can be made up, so agreeing to one isn't enough.** Whoever asked gets the link, whoever agreed gets a code, and neither can get both. The person needs the two, so the second person has to reach them. Raising the role of someone who belongs already takes the code as well.
- **Five wrong codes end a code.** Whoever has the link could otherwise try them all.
- **Somebody always stays in charge.** Removing people doesn't make one person alone again: `tollgate:work-alone` does, for whoever runs Tollgate.
- **An invitation works for seven days, once, for one email address.** Links are shown to whoever invites, since many Tollgates send no email.
- **With single sign-on, people are managed at the identity provider**, and the page says so.
- **Whoever runs Tollgate needs nobody**, at its terminal: `tollgate:invite` and `tollgate:reset-password`. They could change the database as well.

An invitation made while one person worked alone stays good until it ends, and can't be renewed without a second person afterwards.

No dependency was added.

**Trade-off:** letting in an engineer takes two people a minute each, and a message by phone or chat.

See THREAT-MODEL.md, T54.

## 0096 A project can be for the people it names

**Decided:** December 2026. Adds to 0010.

Everyone in an organization saw every project. That is right for a small team, and wrong once a company has one for salaries.

- **A project is open to its organization until a chief engineer limits it** to the people they choose, on the project's page. Chief engineers, rule approvers and auditors always see it, since they answer for all of them. The page lists who that is.
- **Not seeing it means it isn't there.** Its runs, proposals, lessons, numbers and notifications are missing everywhere, and its address answers like one that doesn't exist. The core decides it (`people::sees_project`), and every list asks the same query.
- **What is made of several projects follows the strictest.** A study that read a limited project is only for those who see all it read. Trying out rules counts only the runs the person sees, and says that it does.
- **An approval counts only while its person sees the project.** It is asked again at delivery, like the role.

No dependency was added.

See THREAT-MODEL.md, T55.

## 0097 A way in ends by itself

**Decided:** December 2026. Changes 0004 and 0016.

- **Every API token ends**, after 90 days unless its person says otherwise, and after a year at most. The page **Your sign-in** lists a person's own tokens and cancels them. Whoever is in charge can cancel anyone's. Tokens from before end 90 days after the update.
- **Signing in through the company lasts 12 hours** (`TOLLGATE_SSO_HOURS`), however busy the session is. Then the provider is asked again, so whoever was removed there is out within that time.
- **Their API tokens stop 30 days after their last sign-in**, since nobody has vouched for them since.
- **A password doesn't go around the provider.** Once someone has come through it, their password opens nothing. Accounts that never did keep theirs, for the day the provider is down, until `TOLLGATE_PASSWORD_SIGN_IN=false`.
- **Someone the provider signs in can't join another organization by invitation.** It speaks for one.

The core decides all of it (`people::session_holds`, `token_holds`, `password_opens`).

No dependency was added.

**Trade-off:** a pipeline's token has to be renewed at least once a year.

See THREAT-MODEL.md, T56.

## 0098 A second step after the password

**Decided:** December 2026.

- **Anyone can turn on a second step**: a code from an authenticator app (RFC 6238), or one of eight codes to put away. A code opens once. The core decides which count (`second_step`), and the app computes the keyed hash.
- **It takes the password to turn it on or off**, and to make new codes. Whoever runs Tollgate can turn it off for someone who is locked out, with `tollgate:reset-password`.
- **The People page shows whoever is in charge who has it on.** It isn't forced. A company that wants to force it has an identity provider.
- **We draw the QR code ourselves**, in about 240 lines with tests against known codes. A service would learn the key, and a package is one more to trust.

No dependency was added.

See THREAT-MODEL.md, T56.

## 0099 Where a model gets code takes two people

**Decided:** December 2026. Changes 0020 and 0084.

A model route says which server gets the code, and on whose key. That is as much as any rule says, so it takes as many people.

- **A new route, a new address, another key or more sensitive code** waits for someone else who approves rules, once an organization isn't one person's own (`people::need_for_route`). Prices, limits, a cheaper model or less sensitive code don't wait.
- **Runs keep using the old values until then.** A new route takes no run before.
- **What is approved is what was read.** The approval carries a hash of the values the page showed. If they changed meanwhile, it is refused and the page shows the new ones.
- **The journal has who asked, who agreed, and both sets of values.**

No dependency was added.

See THREAT-MODEL.md, T57.

## 0100 One page says who did what

**Decided:** December 2026. Adds to 0045.

The journals had it all, and only a program could read them. The Activity page puts the organization's journal and every run's into one list, in plain sentences, newest first: who did what, who agreed, and what it was before. It narrows to a person, a kind, a project or a time.

- **It reads the journals and nothing else**, so it can't disagree with them, and it says whether the organization's is still the chain it was written as.
- **It is for chief engineers, rule approvers and auditors**, who see every project.

No dependency was added.

## 0101 A server is one image, one Compose file and its workers

**Decided:** December 2026. Adds to 0035 and 0036.

Tollgate runs well from a folder on one computer. A team had to find out by itself how to put it on a server.

- **The release has an image for the server**, made from the same signed Linux binaries, for x86-64 and Arm. Its base is pinned by digest. It runs as a user without rights, on a file system it can't write to, with no way to Docker, so it never runs an agent. The release tries it the way people run it before it is published (`deploy/try.sh`).
- **`deploy/compose.yaml` has the rest**: Postgres on a network of its own, a queue, and Caddy, which gets the certificate. `tollgate:server-settings` writes the `.env` it needs, with new keys.
- **Agents and checks run on workers**, which call the server. Giving the server's container the machine's Docker instead would make every hole in it a hole in the machine.
- **For a few people one Linux machine is enough**, with `deploy/tollgate.service`.
- **Only known names are answered.** In production that is the host in `APP_URL`, `TOLLGATE_HOSTS`, the address E2B uses, and the name agents call the gateway by. Until now that last one was missing, so agents couldn't reach their model with `APP_ENV=production`.
- **Only named proxies are believed** about who is asking (`TOLLGATE_TRUSTED_PROXIES`). Without one, sign-in limits count the address that connects.
- **Kubernetes files wait** until someone needs them. The image is the hard part.

No dependency was added to Tollgate. The image has Debian's git, curl and Postgres client.

See THREAT-MODEL.md, T58.

## 0102 A backup is one file, and goes only into an empty Tollgate

**Decided:** December 2026.

- **`tollgate:backup` writes one file while Tollgate runs**: the database in one consistent state (`VACUUM INTO`, or `pg_dump`), and the delivered changes. With `TOLLGATE_BACKUP_DIR` set, one is made every day and those of the last 14 days stay. One a person makes removes nothing. The Exports page shows them. If the newest is two days old, whoever is in charge sees it on their dashboard: a backup that stopped is otherwise noticed on the day it is needed.
- **The keys stay out.** `APP_KEY` encrypts the tokens in the database, so one file with both would open everything. The backup says which key it needs without telling it.
- **`tollgate:restore` never writes over anything.** It takes only a database with nobody in it, that nothing else has open, and a work folder without another Tollgate's changes. It checks every file's hash first, and refuses a backup from a newer version or with another key.
- **What was put back waits.** Someone may only be trying a backup, with the real Tollgate at work. Two of them would start the same tickets, send the same records and use up each other's sign-ins, because most services renew one only once. So it does nothing by itself until a chief engineer says that it is the one in use. We considered a flag on the command and decided against it, because the one who forgets it is the one who needs it.
- **It never gives a run a number that was used after the backup.** The branches and the signed evidence of those runs are still out there.
- **It says what going back means.** Runs that were under way are stopped, since their sources aren't in the file. Marked tickets are switched off, since those that started after the backup would start again. Everyone signs in again. People removed since are back, and so are tokens cancelled since, and the command says to look at them first. The journals are checked, and each organization's says that it was put back.

The hashes find damage, not a person who changes a backup on purpose. Whoever can write it could as well write the database.

No dependency was added. It uses the system's `tar`, and Postgres's own programs.

See THREAT-MODEL.md, T59.

## 0103 What 1.0 promises

**Decided:** December 2026. Changes 0064.

A 1.0 says that people can build on it. So we wrote down what they can build on, in [STABLE.md](STABLE.md), and tests hold it: the API, the evidence, the rules, the settings and commands the guides name, and updates from any 1.x to a later one.

- **`GET /api/version` answers with Tollgate's version**, and needs a token now. It named the framework's before, to anyone.
- **An update is tested with a database of the last beta** that has people, rules, a delivered change and its evidence in it (`tests/promise.rs`).
- **The pages, the database's tables, the worker protocol and the crates aren't part of it.** They have to be able to change.
- **1.0 says what hasn't been tried.** Nobody outside the project has reviewed the threat model yet. We considered waiting for a review and decided against it, because a review needs people who use it. The README and the release say so on top.

## 0104 A page never waits for a big repository

**Decided:** December 2026.

The first run in a company's repository, with 33,000 files, took 9 seconds to open while its change waited for approval, and approving ended in an error after 30, although it had worked. The page rebuilt the candidate from every sealed file each time. So did approving, and then the `sync` queue delivered the change before the page got its answer.

- **The page goes by a list of the sealed files**, written beside them when they are sealed. The core takes the list only if it hashes to the tree hash recorded in the database, so changing the file can't change which files it names or what is in them. The patch, the report, the change list and the verdicts are still checked against it, and a change that doesn't fit gets no code. A run without a list, sealed by an earlier version, has its files read as before.
- **Approving and delivering still read every file.** The list says what was sealed, not what is on disk now. So the page can show a code for a source that was changed on disk since, and approving then refuses it.
- **Delivering reads the source once less.** It read it a second time right before copying it. The copy is hashed too, and refused unless it is the sealed source, so the second time told nothing new.
- **Files are read on up to eight threads.** What comes out is the same as with one, errors included.
- **Approving waits a second for the delivery, then answers.** A small change is delivered by then, and the page of a big one follows it. The server finishes what is under way before it stops, and `workflow:recover` goes on after a crash. A page that starts a run on someone's own computer waits 20 seconds for its source, for the same reason.

We considered showing the code the change was proposed with, without checking anything. We decided against it: the code would stand beside a change nobody had compared it with.

No dependency was added.

## 0105 A patch is built from the changed files alone

**Decided:** December 2026. Changes how 0008 builds a patch, not what comes out.

After an agent finished, building its patch copied the whole sealed tree into a throwaway repository and had Git add and commit every file. In a repository with 33,000 files that took one to two minutes for a one-line change.

- **Only the changed paths go into the throwaway repository**: what was sealed there, then what the agent left. The bytes are the same. Git reads no attributes from the tree and looks for no renames, so what a patch says about a path comes from the two versions of that path. Approvals bind to the patch's hash, so this has to hold for any tree.
- **A test holds it.** For random trees and changes, `Patch::build` must give the bytes the old way gives, which the test still does step by step, or refuse where that refuses. The trees have attributes that turn text into binary or convert line endings, execute bits, symlinks, files in place of folders and the other way round, and names that sort between a file and a folder of the same name. One patch with every kind of change is pinned to the digest it had in 1.0.0.
- **Every check is still there.** Both trees are read in full first. A work tree that isn't what was inspected is refused, and so is a sealed tree with any file changed, also one the agent never touched. The copies in the throwaway repository are hashed too, so a file that changes after that is refused. At the end the sealed manifest with what Git was given must have the expected tree hash.
- **Git still checks the names of the files that stay out.** It refuses a tree with a name such as `git~1`, or a symlink at `.gitmodules`. It gets those names without the files.

On a made-up repository with 33,000 files (803 MB), a one-line change took 79 to 105 seconds before and takes 4 to 5 now, on a busy Mac. Most of that is reading both trees. We considered reading only the changed files of the seal, which would halve it, and decided against it: a source that was changed on disk would be noticed only later, when the checks run.

A file in place of a folder is still refused, as before (until 0107).

No dependency was added.

## 0106 Ready security lists, at three moments

**Decided:** December 2026. Adds to 0039, 0059, 0072 and 0076.

The same holes come back in every project: a login that lets anyone guess, an admin page that only hides its buttons, a newsletter that carries anybody's links. People who build alone often learn of them from whoever gets in. So Tollgate brings eight lists: login, super admin, customer data, marketing messages, payments, file uploads, API keys and forms. Each has five to eight points in plain words, and each point says what to do and how bad it is without it.

- **Before the work, the agent gets the lists its task touches.** Words in the task choose them, such as "sign in" or "campaign". The start form shows which and why, and a person can add one. They are kept on the run, and later attempts keep them.
- **After the work, the change is looked at too.** A list also counts when the change touches a path or adds a word it is about. The page then says that the agent wasn't told.
- **Another agent goes through the points** and says for each whether the change meets it, where, and what to do if not. A level's rules can name one (`review.security`). It runs in a sandbox of its own that can only read, after the reviewers. For a run on someone's own Claude plan the terminal offers it, or `tollgate:security` does it later.
- **An open point needs a look.** Whoever approves ticks each one, and the journal and the evidence keep which. Where the rules name an agent, an open point also asks for the approvals they say. Alone, that is one person looking twice.
- **No answer is not a pass.** If the rules ask for the check and it fails, the points count as not looked at. A point the agent leaves out counts as open.
- **A project you already have gets a check-up.** An agent reads the whole of it against the lists. Each open point is a suggestion, the worst first, and one click starts a run that fixes it.

The core has the lists, the words, the reading of the answer and what has to be looked at (`security`). The app calls it.

We decided against:

- **Blocking a change with an open point.** The agent can be wrong, and a person decides. The rules can ask for more people.
- **Letting a person's own check count for an approval.** It runs on their computer, so it is advice, like a guide. What it leaves open still has to be ticked.
- **A model that decides which lists apply.** Words can be read, tested and explained on the page. They miss a feature nobody names, and then a person can add the list.
- **Lists of an organization's own,** for now. The points here are the ones that hold everywhere. An organization's own can stand in the files its agents read anyway, such as `CLAUDE.md`.

No dependency was added.

**Trade-off:** an agent told 20 points reads more, and a check takes a few minutes and some of a plan. Neither replaces a security test by a person.

See THREAT-MODEL.md, T60.

## 0107 What is deleted goes first

**Decided:** December 2026. Changes how 0008 and 0105 build and apply a patch. Patches that were right keep their bytes.

Three changes an agent can make had no patch, or a wrong one:

- **A file in place of a folder.** Deleting `a/b` and adding `a` failed with "File exists", because `a` was added while the folder was still there. Now everything the change deletes goes first, with the folders that leaves empty, and then the rest is added. A change carried on to the next attempt (`test_writer::carried`), the joined parts of a team (`team::join`) and a change that comes back from a worker (`Bundle::apply`) do the same.
- **A rename in letter case alone,** `Foo.rs` to `foo.rs`, on a disk that ignores letter case, as on macOS. `git init` notices such a disk and turns on `core.ignoreCase`. Then `git add` keeps the old name, and the patch was empty. Tollgate turns the setting off and has Git read the changed files into an empty index. With the old index, Git asks the disk whether `Foo.rs` is still there, and the disk says yes.
- **Any change, with Git attributes of one's own.** The throwaway repository read the attributes file of whoever runs Tollgate, and the system's. `* text eol=lf` there converted line endings, so the patch didn't give the tree it promised. Now it reads neither, and `git init` copies no template, which can hold attributes too.

**We build the patch for a rename in letter case and don't refuse it.** The scope check lets such a rename pass on purpose (0023), the patch is right on every other system, and people do rename `button.tsx` to `Button.tsx`. The patch is the one Linux gives: one file goes, another comes.

`git apply` doesn't take that patch on macOS. Before it changes anything it looks whether `foo.rs` is there, and finds `Foo.rs`. So `Patch::apply` gives Git the deletions first and the rest after. The result must still have the promised tree hash. The command for a repository on one's own computer has two steps for such files as well.

In a team a part may make such a rename too. Joining compares names without letter case, so it took the old and the new name for two changes to one file and refused them, even from the same part. Now it takes one part's deletion and addition of a name. It still refuses a name that two parts changed, and two files of one name from the same part.

Delivery sends files and not the patch. Two things there would have stopped these changes:

- **GitLab carries out a commit's actions one by one,** as its source shows, so deleting `a/b` would fail once `a` is a file. Deletions are sent first now, to every host.
- **GitHub and GitLab list a file that moved once,** with its old name beside the new one. The check of the delivered commit counted one file where two were approved, and refused. It now reads both names. It still asks for exactly the approved paths and contents.

The random test that compares a patch with the old way of building it (0105) expected a refusal for a file in place of a folder. It now applies those patches instead, and any other refusal must be the one over a name Git doesn't take. The old way it compares with is unchanged.

No dependency was added.

**Trade-off:** a patch that deletes files and changes others takes two runs of `git apply`, a few milliseconds more. If the second fails, the first has already deleted files, but the tree is a copy and is thrown away.

## 0108 The dashboard is a road

**Decided:** December 2026. Replaces the two views and the lists of 0063 and 0065 on the dashboard. What is listed as whose stays as it was.

The dashboard had four figures, a map, and three lists of runs. Each was right, and a person still had to put them together: this title in the list is that dot on the map. Now there is one picture. Each project is a garage, each run a truck, and the person is the gate. It is the way the code already describes the system: a boundary, with someone who decides what passes.

**It has to be useful, not only nice.** Every place and truck answers a question a person comes with, and offers the next step:

- **What needs me?** The gate lists everything that waits, not only changes.
- **Is it stuck?** A run says how long its step has taken and how long the step usually takes in that project with that agent: the middle of the last 20 runs, and nothing until there are three. It counts as slow at twice that, and never before two minutes over.
- **Why did it stop?** What was turned back stays a week, with its reason. **Try again** opens the start form with the task and the reason, or reads the ticket again as it is now. It starts nothing by itself. The new run starts afresh and remembers which one it tries again, so that one leaves the road, whatever the person made of its task.
- **What did I miss?** The browser keeps where each run was when the person last looked. Afterwards it says what happened, and the trucks drive the rest of the way. Nothing about it is sent to the server.

**Nobody approves on the road.** The button leads to the run's page, where the exact change is. A picture is no place to read a diff, and a click beside a truck must not be an approval.

**Our own WebGL, no package.** The road is some boxes, a shadow and a sun. A 3D library would be the largest package the console has. What decides where a truck goes is apart from the drawing and has tests of its own: where runs stand, which way they drive, what a press finds, what counts as news. The names are HTML over the picture, so they can be read, pressed and tabbed to. A browser without WebGL 2 gets the flat map of 0065.

**It rests when nothing drives.** It draws about a dozen pictures a second then, and none when it isn't on the screen. People who asked for less motion see each truck where it belongs, at once.

**True times.** Tollgate looks at an open pull request every few minutes and writes what it read to the run. The dashboard took the time of that for when the run was delivered, so it said "just now" for days. It now asks the journal, also for what was done this week.

No dependency was added.

**Trade-off:** 3,400 lines draw a picture and answer a press on it, where plain lists took a few hundred. They stand in one folder, and the lists are beside the road. Four garages and two code hosts have room; the busiest projects get them, and the others are one press away.

## 0109 The run's page says what is left after the approval

**Decided:** December 2026. Changes one part of 0060, which ended a run for a folder with one command, because nothing would ever tell Tollgate about a merge. That Tollgate leaves the folder itself to its owner stays as it was.

The first person who used this on their own project approved a change, ran the command, committed, pushed, and came back to a page that still said "Approved. Take the change into your folder". They asked what they had missed. Nothing had told Tollgate, so it said the same thing for ever.

**Tollgate looks in the folder while the page is open.** From that it knows how far the change is: in the folder, committed, pushed, merged. It shows one next step, not four, and looks again when the person comes back to the page. It keeps nothing of it: the folder is the truth, and it can go backwards.

**It recognizes the change by what it does to the files, not by the name of a branch or a commit.** People rename branches, squash, rebase, split a change into several commits and delete the branch afterwards. The trust core compares what each commit since the run's own does to each file with the approved patch, like `git patch-id --verbatim`. A file that isn't as approved is named, because nobody approved the difference.

**It only looks, and offline.** Git runs with no network, no lock and no hook, and none of the programs a repository can name in its settings (T61). So a merge on the code host is seen only after the person fetches, and the page gives them that command. Fetching ourselves would use their sign-in without asking.

**The commands stay with whoever asked for the run.** They name folders on this computer. Everyone else who sees the run sees how far it is.

**What it says is no gate.** Nothing is allowed or refused because of it. The run was delivered when the patch was written, and its record ends there.

No dependency was added.

**Trade-off:** the look costs a second in a large repository, so the page loads without it and fills it in. A change that was edited much before it was committed may not be recognized, and then the page offers the first step again.

## 0110 Checks go on without the terminal, and say how long is left

**Decided:** December 2026. Changes one part of 0059: a run no longer goes on inside the terminal in which its change was handed over.

On the first real run, the checks were a quarter of an hour of work. Its person closed the lid of their Mac meanwhile, so they took three hours, and the page said "running" all that time. Nothing had said how long they would take, that the lid had to stay open, or whether the terminal was still needed. It was: with the `sync` queue, which one person on their own computer has, the rest of the run worked inside `tollgate:claude`, so closing the terminal ended the checks as well.

**The run goes on in a program of its own.** `tollgate:claude` stores the change and starts `tollgate:go-on` in a process group of its own, which neither a closed terminal nor Ctrl+C reaches. The terminal only watches. The command takes a run on from a change that was already handed over, and no other, so typing it gives nobody anything they didn't have. What it logs goes to `storage/logs/apart.log`. If it can't start, or fails, the terminal goes on with the run as before. With a queue that has workers of its own nothing had to change.

**A Mac is kept awake with its own `caffeinate`,** while an agent, a reviewer or a check works on it, in a sandbox here or as a worker. It ends with the work, and with Tollgate should that be killed. It only stops the Mac from falling asleep by itself: the screen still turns off, and nothing keeps a closed Mac awake, so on a Mac with a battery the page and the terminal say to leave the lid open. Changing the energy settings would do more, and would need the administrator's password and outlive the run. `TOLLGATE_STAY_AWAKE=false` turns it off. Other systems are left as they are.

**How far the checks are is measured, not guessed.** The sandbox marks when each check begins and ends. How long one usually takes is the middle of what it took when it passed, with the same command, in the project's last 20 runs. One earlier run is enough, unlike on the road (0108): a check does the same each time, and an agent doesn't. Where one never passed, or takes far longer than usual, the page gives no time instead of a wrong one. A worker says when it is done and not how far it is, so its checks go by the clock.

**Nothing heard is not "running".** The program that runs the checks says so at least every ten seconds. After a minute without word the page says that they stand still. A program's own clock rests while the computer sleeps and the clock on the wall doesn't: the difference is how long it slept. That time counts neither for a check's time nor against its limit.

**It is a display, and lives in the cache.** Nothing is allowed or refused by it. The report, made and stored as before, is what a check said.

**Two programs may meet.** If a computer sleeps for long, another program may go on with the run, and then the first one wakes up. Each lays out the checked tree in a folder of its own, and a program that lost the run stops its checks.

No dependency was added.

**Trade-off:** a check that suddenly takes three times as long makes the time left wrong until it counts as late, at twice its usual time. And while a run is at work, a Mac on battery uses more of it than one asleep.

## 0111 One command goes from the approval to the merge

**Decided:** December 2026. Adds to 0109: Tollgate still only looks, and a person can have it do the steps with them.

The second real run went from its task to its merge without trouble. But after the approval its person made five trips between the browser and the terminal, one for each command. They pressed "done" before one of them had run, and in the end the folder stayed on the run's branch, ten commits behind the one the next run starts from. The Mac went from 49% to 15% of its battery meanwhile, and nothing had said a word.

**`tollgate:take-home` asks and then runs what the page shows.** There is one source for each command, so what the page's tests prove is what it runs. It is printed before it runs. A step that is done isn't asked for again, because the command looks in the folder like the page does. So leaving at any point is fine, and it is the same command for every step.

**It is the person, not the server.** 0109 keeps Tollgate from changing the folder and from using anyone's sign-in unasked. This command runs in the person's own terminal and asks before each step, with their Git, their hooks and their sign-in, as if they had typed it. The server never runs it, and no button on the page does. A button would have been shorter, but then whoever reaches the page could push with the sign-in of whoever started Tollgate.

**Nobody there is a no.** The console's prompts take their default when there is no terminal. Here they have none, so a script or an agent that runs the command changes nothing. It can't approve either: it waits for that, and approving stays in the browser (T62).

**Tollgate's keys stay with Tollgate.** A commit runs the repository's hooks, which are programs of the repository. Git gets the environment without what `.env` added and without the model routes' keys, like Claude Code does (0059).

**The end of a run is the folder back where the next one starts.** Once the change is merged, the folder goes to the main branch with `git pull --ff-only`, and the run's branch goes with `git branch -d`. Neither can lose work: where they aren't sure they refuse, and the command says so. The page shows the way back as well.

**A battery is part of the checks' weather.** The page and the terminal say how full it is while a run works on a Mac that isn't plugged in, and more clearly below 30%. Tollgate doesn't stop or slow a run for it.

No dependency was added.

**Trade-off:** after the form for a pull request is open, Tollgate still doesn't know what becomes of it without a sign-in on the code host. So the person says when it is merged, and the command asks Git whether it is.

## 0112 Say what a yes does before it is given

**Decided:** December 2026. Adds to 0019, 0038 and 0109.

We tried an idea from MiroFish: before a person approves a change, made-up people with different jobs try it and say what would go wrong. The trial took three changes of this repository whose faults had come out later. The made-up people found none of the three, so the idea wasn't built. They did name other things, and we checked each in the code. Six were true, and most had one cause: someone says yes, and Tollgate already knows something they don't.

**A version of the rules names the projects it would stop.** The levels' limits on the class of the code were combined and enforced correctly, but only when a run started. Tollgate now asks the same question of every project the reader may see while the version waits, and says it only where a project may have runs today and couldn't after. It is a warning, not a refusal: stopping work on sensitive code is what the limit is for. The replay asks it too.

**The look in the folder reads files that nobody staged.** 0109 compared commits and the index only. The core now also compares the work tree, by the bytes of plain files. Git isn't asked for a difference of the work tree, because a filter that the repository names could run then. What is offered next stages the approved patch itself while nothing of the change is staged, so later edits in the same files stay out of the commit.

**Disconnecting counts what people did, not only what is set up.** A tracker without a watched list is still in use if people give runs its tickets. Ninety days back count.

**The page names people.** The trust core says whose approval would lower what is missing. The app gives it the members with a role that approves changes who see the project. If they are too few, the page says so. Everyone who sees the run sees these names, as they see who approved.

**The evidence has the role each approval counted with.** It is a new field, so what reads the evidence today goes on working.

**The packs match names, not only folders.** `consent` and `audit` are matched anywhere in a name. `phi` is three letters that are in "graphics" too, so it counts only as a word of its own, set off by a dot, a dash or an underscore. Whoever added a pack before keeps their version: a pack is only where rules start, and rules only change by a new version that is approved (0019).

No dependency was added.

**Trade-off:** a name in one word, such as `PhiExport.ts`, can't be told from "philosophy", since protected paths ignore letter case. A project with such names has to add its own paths.

## 0113 A bug is shown before its fix and after it

**Decided:** December 2026. Adds to 0059, 0072 and 0089.

Whoever approves a bug fix reads it, sees green checks and believes that the bug is gone. Nobody has shown them. The checks were green while the bug was in the code, so they can't tell. A test by the agent that made the fix asks for what that agent made.

We tried something else on ten bug fixes from the past of a real project. An agent that had only the report and the old code wrote steps that show the bug. A program ran the same steps on the old code, on the real fix, and on a fix that we had made wrong on purpose. The bug showed on the old code all ten times, and on the wrong fixes all ten times. Nine of the real fixes came out right, and the tenth had really left out two cases of its report. It took about four minutes for each, less than the project's checks.

**Whoever writes the steps never sees the fix.** It is a new Claude Code with the task and the code as it was before. It can only read, like the one that writes a guide (0072). It isn't told a person's notes on earlier attempts either, because they may describe the fix. So its steps ask for what the task says, not for what was made.

**A program runs them, twice.** Each time on a fresh copy, once of the old code and once with the change, in the sandbox of the checks: the same image and limits, no network, and services started for that try alone. Nothing is prepared for them. The writer is told the commands of the checks, which show how the project gets ready.

**The bug has to show first.** Steps that find no bug in the old code say nothing about the new code, so that one isn't tried. The writer gets one more try and is told what came out on the old code, and only that.

**Three ends that can't be mixed up.** The steps end with 0 if everything came out as the task says, with 20 if the bug shows, and with anything else if they didn't work. For each thing they try, they print what they did, what came out, what should have, and whether that is right. The trust core reads both. A crash, a time limit, or an end that doesn't fit what was printed is "can't tell", and never "gone".

**It counts for nothing in the approval.** Like a guide, it is in no score, requirement or candidate. The steps run code that the change brings, and that code could answer them alone. The page shows both results beside each other where a person approves, and what the steps don't check.

**For now it is for a run on a person's own Claude plan.** `tollgate:claude` asks once, while the checks run, if the task reads like a bug. `tollgate:proof` does it later. Like the checks (0110), it goes on when the terminal is closed. A run that is decided meanwhile ends its proof.

**A later try hides nothing.** Every proof stays. One that came to nothing never takes the place of one that says something, and where two say the opposite, the page shows both.

**The writer may say that it can't.** A bug that needs the internet, a real screen or another company's system doesn't show in a closed box. Then the page says so and why, and no steps are made up.

We decided against:

- **Rules that ask for it,** until it has shown its worth on real runs. The same goes for agents in the sandbox, for workers and for marked tickets.
- **Keeping the steps as a test of the project.** They would be a change nobody asked for. A test that stays is the test writer's to write (0089).
- **Stopping a change whose bug still shows.** The steps can be wrong, and the person sees both results.

No dependency was added.

**Trade-off:** it shows that one bug is gone, and nothing about what else the change does. It takes a little of a plan, and the computer has more to do while the checks run.

See THREAT-MODEL.md, T63.

## 0114 A task has a road of its own

**Decided:** December 2026. Replaces the map of 0065 on a run's page and the small picture of a team (0088, 0089), and looks like the dashboard of 0108. What the page says about each step stays as it was.

A run's page drew Tollgate in the middle and everything else around it. The owner found the dashboard's road clearer, because a road shows what comes next. They also wanted to see something the map had no place for: the agents that work on one task, and what goes from one to the next.

**One road, in the order of the work.** It starts at the project's garage. Whoever works on the task has a yard beside it: the lead, the test writer, the coders. Those who work at the same time are across the road from each other. Then comes what every change meets: a house where Tollgate puts the parts together, the arch of the rules, the hall of the checks, a desk for each agent that reads the change, the person's gate, and the bridge to the code host or the folder. A run gets only what it has, so one agent alone has a short road. A part of a team's task ends where it joins the others, and a run that only reads ends at its person.

**It shows what happened.** Where the trucks are, and how everyone stands, comes from the run's journal, its plan and the rules it started under. The trucks drive on when a step is done, and a person can go back to any step or play the run from its start.

**Press an agent, and its card says what went through its hands:** what it got, which files it may change, what it handed over, where it worked and what it never sees. That last line is why one agent's word on another's work counts for something. The one that writes the tests never sees the code they are for, and no reader sees what another one said. The files it may change are the lists the server holds it to: one for each level of the rules that names any, and one for its part of a plan.

**"What if" follows the run's own rules.** The agent changes a protected file, a test, or another agent's file. The code is wrong. The person sends it back. A line changes after the approval. The road plays what these rules do then, and says "This didn't happen" the whole time. It offers only what they have an answer for, and never what did happen. For a run that is still under way, **See how it will go** plays the rest of the way. While a team's plan waits, that follows every change a person makes to it.

**Nobody approves on it,** as in 0108. Pressing the gate goes to that step, and the button stays beside the exact change.

**The website draws its example with the same code.** `resources/js/site/` makes one file of the app's own road and a made-up task. The Pages workflow builds it, and the page loads it only when somebody comes near it. So the website can't show a road that Tollgate doesn't have.

**A browser that can't draw it gets the flat map of 0065.** The names are part of the page, as in 0108, so they can be read out, pressed and tabbed to. Where two would cover each other, one moves and keeps a line to what it names. People who asked for less motion see each moment at once.

We decided against:

- **A network with Tollgate in the middle.** The website had one for a day. It shows who is connected with whom, which is almost the same for every task, and not what happens next.
- **The same picture in every run,** with grey yards for agents it doesn't have. It would show what Tollgate can do, on a page that is about what was done. The what-if with a team is for that.
- **A copy of the road for the website.** It would soon show something else.

No dependency was added.

**Trade-off:** about 2,700 lines draw one task, beside the 3,400 of the dashboard's road, and the two share what they can. The two pictures in `site/` are still copies, for the README and for browsers that can't draw the road.

## 0115 A run's page starts Claude Code

**Decided:** December 2026. Changes one part of 0059, where Tollgate never started Claude Code itself, and adds to 0088, 0094 and 0110.

The owner asked why Claude Code couldn't be started from the page, and why they needed a terminal at all. The terminal was there so that a person could say yes or no to what Claude Code wants to run. The agents of a team (0088) had shown that it does a task well with nothing to run: Tollgate runs the checks anyway, in its sandbox, and says what failed.

**A press starts the person's own Claude Code, signed in as them.** It is the program they installed, as it is, with every way to sign in that it has. As in 0059, Tollgate offers no sign-in, never sees one, and passes no request on. The usage is the person's own, and it stops at the share they set.

**Nobody sits beside it, so there is nothing to say yes to.** It gets what reads and edits files in the run's copy of the project, and nothing that runs a command. The settings, hooks and servers a project brings aren't loaded, only Tollgate's own, which keep it out of the paths the rules protect. What it hands back is taken for no more than what a terminal hands over: the change is rebuilt on Tollgate's own seal, held to the rules, checked in the sandbox and approved by a person.

**Only whoever started the run, and only where they have the one account.** Claude Code runs as whoever runs Tollgate. With several accounts, a press would spend someone else's plan on someone else's computer. The trust core decides (`own_computer::may_start`), at every press. An API token can't press it, and nothing presses it for a marked ticket or an answered pull request, because nobody has read those yet.

**It works in a program of its own,** like the checks of 0110: `tollgate:claude-alone`, in a process group that neither a closed page nor a restart of Tollgate reaches. The press leaves a session in the database, and the program does nothing without one, so typing the command starts nothing. It holds a lock on the run, so a second press or a terminal can't work in the same folder. If that program is killed, its Claude Code can go on to the end of its task. So the folder names the one at work there, and whoever opens the run next, or gives it up, ends it first. It is known by its number and by when it began, so nobody else's Claude Code is ever ended for it. Some version managers put a script in place of `claude` that starts the real one, so each has a process group of its own and is ended with all of it.

**It goes on by itself where someone said so.** After failed checks it takes the next attempt if the rules retry them (0066). It also goes on when its person starts a team's plan or sends the change back, if they started Claude Code from the page before. A run that its person opened in a terminal waits for them there, until they press the button again. Whichever they choose, it finds what was done before and what they added. A terminal also shows what Claude Code said last. What was left half done isn't handed over there by a mere Enter: it goes on.

**The page shows what Claude Code prints:** what it reads, looks for and changes, and what it says. That is for looking at. What it made is read from its files. The same words say how much of the plan is used, so agents with nobody beside them now stop at the share as well, those of a team in a terminal included.

**Stopping is a normal way to end.** The page keeps one reason: its person stopped it, their share or the plan is used up, nobody is signed in, it took too long, the rules refuse what it changed, it ended without a change, it failed, or it is gone without a word. What it did stays in its folder. When it goes on it gets the task again, what is there already, and everything its person ever added. Files the rules refuse are put back from the seal first, and it is told so. A message says why it stopped, unless its person stopped it or was told already that a limit of the plan is reached. Nothing is left to send one when the computer was switched off. Then only the page says it.

**Changing nothing can be an answer.** With no change there at all, it counts as a question, and the run waits for its person. With one there, it may be right as it is: whoever was stopped at the very end has nothing left to do, and whoever comes after a team starts from the whole change of that team. Tollgate can't tell that from a question by the words. So the change goes on to the checks, and what Claude Code said stands above it for whoever approves. If the same change fails its checks again, the trust core stops there (0066).

**What it says at the end stands above the change,** because there is no terminal to read it in, and marked as its own words. It names what it left open. It is also a text that wants to be believed, so it is laid out without anything to click, hidden characters show, and what Tollgate checked stands below it.

Tried on 2026-12-28 with Claude Code 2.1.358 and a real plan, on a made-up shop. It did small tasks in about half a minute. Stopped in the middle, it went on without doing its work twice. A change that failed a check came back repaired, with nobody doing anything. A team of three worked at the same time and handed over one change. It also showed what was missing: the page didn't name the files of one that had stopped, and lost what it said at the end. With its program killed, Claude Code worked on for 24 seconds and finished its task, which is why the next one ends it first.

We decided against:

- **A chat on the page.** With its questions about commands it would be a terminal again, in a browser. Whoever wants to talk with Claude Code while it works opens one.
- **Letting it run commands in Claude Code's own sandbox.** Anthropic says that this sandbox is no security boundary, and here nobody would be watching.
- **The button on a shared server.** It would need everyone's Claude Code there, signed in as them. For a team there are agents in the sandbox, and the terminal on each person's computer.

No dependency was added. The database has a table for the sessions, and a run remembers whether its person works on it in a terminal.

**Trade-off:** Claude Code can't try what it writes. A mistake that a test would have shown it at once now costs another attempt. A task that needs a command, such as one that adds a package, is still one for the terminal.

See THREAT-MODEL.md, T64.

## 0116 One press connects Jira, Datadog and a GitHub of one's own

**Decided:** December 2026. Changes 0062 and 0069. Sentry, and what happens with several Jira sites, have changed since: see 0117. Bitbucket and Slack now connect this way too: see 0118. Each server has a page of its own to come back to: see 0119. Linear and GitLab know Tollgate now: see 0121. What Tollgate asks Atlassian for, and how it reads the answers, has changed: see 0125.

The owner asked that no integration needs a token copied by hand: Tollgate opens the service, the person allows it there and comes back. 0069 had built that way and stopped a step short of it. A service has to know an app before anyone can allow it, and nobody had told any of them about Tollgate, so each person had to do that first. Jira, Datadog, PagerDuty and a GitHub of one's own took only a token.

So we read again what each service asks of an app that can't keep a secret. Tollgate ships none, because in open source it would be no secret (0062).

**Datadog takes such an app in by itself**, for the API that Tollgate already used. Its own command line signs in the same way. At each press Tollgate introduces itself there, gets an ID, and asks for one permission: to read monitors. Each of Datadog's sites is a world of its own, so the person presses the address they use. 0069 said that Datadog lets apps sign in only for AI tools, which was wrong.

**Jira is asked through Atlassian's server for AI tools.** Atlassian's ordinary sign-in insists on a secret. This server takes an app in by itself, and what a person allows there works nowhere else. Tollgate has it do three things: search issues, read one, and comment on one. It asks for the permissions for these on Jira, and for none that deletes. A person with several Jira sites says which one. Without that, the only one counts, and never a guess.

**What that server answers isn't documented, so nothing is guessed from it.** Who wrote an issue and what it hides decide whether a run may start by itself (0066). An issue whose title, text or state can't be read is refused, instead of being taken for an empty one. One that comes without its text starts no run, because an agent would get only its title. One that doesn't say who wrote it waits for a person. When someone connects, Tollgate searches once, and keeps nothing it couldn't read. Atlassian's users report that the server refuses some calls by mistake, so a question is asked again. A comment is asked for once, because it may be there in spite of the refusal.

**PagerDuty signs people in without a secret too**, once somebody has told it about Tollgate, as at GitLab, Linear, Sentry and Azure DevOps (0069). It says itself which region an account is in, so nobody is asked.

**A GitHub Enterprise server, and a company's address at ghe.com, make a private app like github.com does** (0062). The page asks for the address first. Tollgate first asks whether that server answers it, so that nobody makes an app whose key it can't collect. It keeps which GitHub made the app until its repositories are chosen, and signs in there with the app's own key.

**Atlassian says where people sign in, and is believed only about its own servers.** The person logs in at one of these addresses, and what keeps them signed in is sent to another. The trust core's `connect::is_at` decides about each, also at every renewal.

**One page passes people on from `127.0.0.1` to `localhost`.** PagerDuty and Datadog send people back only to the number, and a browser keeps another session there. The page hands the answer on as it came, on the same port, and does nothing else. It is the same server, and the answer is worth nothing without the session that asked for it. A Tollgate at `localhost` answers to `127.0.0.1` for this, in production too.

**An ID that Tollgate comes with counts only where it fits.** Its owner can now register it once with GitLab, Linear, Sentry, PagerDuty and Azure DevOps, and then one press is enough there as well. PagerDuty reviews such an app first, and an administrator of each account installs it once. These services send people only to the addresses they were told. GitLab and Linear compare the port, so theirs fits `http://localhost:8000` alone. Anywhere else the page asks for an app of one's own, instead of sending the person to an error page. An operator's own `TOLLGATE_*_APP_ID` counts everywhere.

**A press says where it leads.** With an arrow it goes straight to the service. Where something has to be set up or chosen first, the tile says so. A token still works everywhere, one press further away, also from the card of a connection that stopped. Whoever connected with one keeps it (STABLE.md), and Bitbucket, a Jira server of one's own and Datadog's sites for governments take nothing else.

We decided against:

- **A server of Tollgate's own that keeps the secrets, for now.** Bitbucket, Slack and Figma insist on one. Every sign-in would then pass through a server that somebody has to run, pay for and guard. That is a decision of its own.
- **Linear through its server for AI tools.** It would work as with Jira. But Linear's ordinary sign-in needs no secret, only Tollgate registered there once, and its API is documented.

**Tried only with stand-ins.** They answer as each service documents, and Atlassian's as its users report. Nobody has connected a real account this way yet. Until then we don't know whether Datadog takes in every app that asks, nor whether Atlassian's server still answers as reported. If one of them doesn't, the page says so, keeps nothing, and offers the token.

No dependency was added. The database keeps the page of an app that a GitHub made.

**Trade-off:** a signed-in Jira depends on a server that Atlassian can change, and that a company's administrator can switch off. On a server with an address of its own, that administrator has to allow the address first. A token goes to Jira's own API and depends on neither.

See THREAT-MODEL.md, T38 and T65.

## 0117 Sentry sends people back, and Tollgate asks which of several places it may use

**Decided:** December 2026. Changes 0069 and 0116. A sign-in now waits where the question does: see 0119.

The owner registered Tollgate with Sentry, so its public ID ships in `sign_in::BUILT_IN`. Connecting Sentry is one press now, with nothing to set up first.

**On a computer of one's own, Sentry sends the person back.** 0069 had them allow a short code, because Sentry sends people only to addresses an app was told. It takes `http://localhost` and `http://127.0.0.1` with any port for one registered without a port, so Tollgate's own app has both. It can't know the address of somebody's server, so there the code stays, already filled in. The code stays as well for an operator's `TOLLGATE_SENTRY_APP_ID`, for an app somebody made, and for a Sentry server of one's own: nobody told those where to send people, and they work as before (STABLE.md).

**What a person allows at Sentry is for every organization they are in.** Until now Tollgate took it that they choose one there. They don't, so whoever was in two couldn't connect Sentry by signing in at all. 0116 told people with several Jira sites to start again and to type which one. Both were wrong for the same people: those with an organization of their own and one at work.

**So Tollgate asks, after they allowed it and before anything is connected.** They come back to the Integrations page and press the one it may use. The trust core's `connect::place` decides what a sign-in is used for, from what is known before:

- **Somebody named one:** that one. The setup helper can name it too, and the panel shows it before the person goes to the service.
- **A connection stopped:** the one it was for, so connecting it again asks nothing.
- **A connection works:** the one it is for, if the sign-in reaches no other. If it reaches several, the person may want to change, so the page asks and marks the one in use.
- **Nothing is known:** the only one.

In every other case the page asks, and names the place it knew if the sign-in doesn't reach that. So a connection never moves by itself, also not when somebody signs in with the wrong account and that reaches only one other place. Projects rely on a connection, and tickets would be read and answered in another company's Jira.

**The question is for the person and the organization that started the sign-in** (0069), for an hour, and only a place the service listed is an answer. It isn't kept in the session as the sign-in is. Tollgate's pages ask for news every few seconds, and each such request writes the whole session back as it was when it began. Now and then one would have taken the question away without a word. So it waits in the cache, one for each person, with the access in it encrypted. An answer, Cancel or the hour removes it, and so does connecting the service another way.

**Sentry is asked to show its page every time** (`prompt=consent`). It sends whoever allowed Tollgate before straight back, so somebody who used the wrong account there could never have switched to the other one.

**The names are other people's words.** Anyone can call an organization what they like, and two can have the same name. So each shows its address beside its name, and one whose name hides something shows only its address.

We decided against:

- **Using the only place a sign-in reaches, whatever was connected before.** It saves a press, and moves a connection that works without anyone having said so.
- **Asking for the organization first.** Most people have one, and few know the name in its address by heart.
- **Connecting all of them.** Tollgate would read more than the person meant.
- **Having Sentry ask which one.** It can, and it then limits the access to that one, which would be better. But only Sentry can turn that on for an app, not the app's owner.

**Seen at the real Sentry:** its page names Tollgate and asks for reading alone, also when it is asked to show itself every time. It accepts the addresses on one's own computer and refuses any other. The rest was tried with stand-ins, after Sentry's public source. On 31 December 2026 the owner connected a real organization with one press.

No dependency was added, and the database is unchanged.

**Trade-offs:** a public ID is there for everyone to use. Somebody can start a code at Sentry in Tollgate's name and send another person the link, and whoever allows it lets them read that person's organizations. That is so for every program that signs in with a code. The page and the guide say to allow only a code that one's own Tollgate shows. The app also belongs to the owner's account at Sentry. If it is deleted there, the connections made with it stop, and nobody can make a new one until Tollgate ships another. An operator's own ID doesn't depend on that, nor does a token.

See THREAT-MODEL.md, T38 and T65.

## 0118 A small server keeps the secrets that Bitbucket and Slack insist on

**Decided:** December 2026. Changes 0052, 0069 and 0116. The server is online and was tried with real accounts, and Bitbucket is asked to show its page every time: see 0122.

The owner asked for one press at every service. Bitbucket and Slack let only an app with a secret sign people in, and Tollgate ships none, because everyone could read it (0062). 0116 left open whether a server of Tollgate's own should keep such secrets. The owner said yes on 29 December 2026. It is one JavaScript file without packages, in `sign-in-server/`, and runs on Cloudflare Workers.

**It adds the secret and does nothing else.** To a Tollgate it looks like a service that needs none. The person goes there, is sent on to Bitbucket or Slack, allows Tollgate and comes back the same way. Tollgate then proves with a value that never left the computer that the answer is for it (PKCE), and gets the access. A sign-in at Bitbucket is renewed that way too. Code, pull requests and messages go straight from Tollgate to the service, and no other service uses this server.

**It sends people back only to their own computer:** to `http://localhost` or `http://127.0.0.1`, and there only to Bitbucket's page and to Slack's (0119). Anyone can make up a link to it. If it led anywhere else, whoever made the link would get the access of whoever pressed it.

**What it can't tell is a Tollgate from something else on that computer.** Another program there, or a page that one shows, such as an app somebody is building, can start a sign-in of its own through it. It gets the access if the person allows it at the service, where it is called Tollgate. That is so for every program that signs in without a secret. The guide says to allow Tollgate only right after pressing Connect. We don't know yet whether Bitbucket asks a person again who allowed Tollgate before. If it doesn't, the small server has to ask, before it goes online.

**So whoever runs Tollgate as a server registers apps of their own,** and gives their IDs and secrets in the settings (`TOLLGATE_BITBUCKET_APP_ID`, `TOLLGATE_BITBUCKET_APP_SECRET`, and the same two for Slack). On a server a secret is safe, and the sign-ins pass through nobody else's hands.

**It stores nothing.** What it has to know again when a person comes back travels with them, sealed with a key made from that app's secret. There is no database to guard and nothing to delete. It logs nothing, and Cloudflare's own logs, which are on for a new server and would keep the codes people come back with, are switched off in its settings.

**Its checks are in JavaScript,** though a trust decision belongs in the trust core. They protect its own secrets and links, before a Tollgate hears of any of it. The core could be built for it, with tools and packages of its own. We preferred one file that anyone can read in a few minutes, and a test for each check. What a Tollgate accepts is still decided by the core's `connect::accept`.

**Slack gives one channel, and no account.** Tollgate asks for an incoming webhook and nothing else. Slack has the person choose the channel, and what comes back is its address: the same that people have pasted until now, so messages are sent as before. The token that Slack gives the app beside it isn't passed on to a Tollgate. Tollgate keeps the channel's name, to show where it writes. Whoever had no channel there yet hears about everything but their own Claude plan, because others may read that channel too (0083).

**A sign-in at Bitbucket reaches every workspace its person is in.** As with Sentry's organizations, Tollgate asks which one it may use (0117), and `connect::carries` lets it be used for that one's repositories only, like an app at GitHub (0093). Another workspace is connected beside it and moves nothing. When a connection is renewed with an account that isn't in its workspace, Tollgate says so instead of asking for another one. A token somebody pasted works as before.

**A sign-in stays with the app and the server it was made with.** One that came through the small server is renewed there, and one made with an operator's app only with that app. If the app is gone from the settings, or they name another server, people connect again, and what renews a sign-in goes nowhere else. If an app's secret is wrong, the sign-ins made with it wait until it is put right. A renewal that takes a while writes nothing over a connection somebody made anew meanwhile.

We decided against:

- **A secret inside Tollgate.** Some programs do that. Anyone could take it and pretend to be Tollgate, and Atlassian's terms forbid it in open source.
- **Letting the server send people anywhere, after they confirm the address.** People press yes without reading an address.
- **Signing in at the other services through it.** They need no secret, and each more would make the server worth more to a thief.
- **An app at Slack that can write to every channel.** It would save choosing one, and be able to do far more than Tollgate needs.

**Tried only with stand-ins,** which answer as Bitbucket and Slack document, and once as a whole: Tollgate, the small server and two made-up services on one computer. Nobody has connected a real account this way yet.

No dependency was added. The database gets one column, for the name of a channel at Slack.

**Trade-offs:** whoever runs the server, or breaks into its account, could read what passes through it from then on. At Bitbucket that is access to the code of the workspaces a person is in. Nobody has to accept that: a token and a channel's address work as before, and `TOLLGATE_SIGN_IN_SERVER=off` takes the server out of a Tollgate. It has to stay online for as long as people use a release that names it. If it is gone, nobody can connect Bitbucket or Slack this way, and a sign-in at Bitbucket ends within hours. A channel at Slack goes on, because its address needs no renewal. The free plan answers 100,000 requests a day, so somebody who wants to can use them up, and until midnight nobody signs in.

See THREAT-MODEL.md, T38 and T66.

## 0119 Each server sends people back to a page of its own

**Decided:** December 2026. Changes 0069, 0116, 0117 and 0118.

All services sent people back to one page, and Tollgate knew an answer by the random value it had sent along. The server that is asked sees that value too. One that somebody else runs, such as a GitLab server a person connects by its address, could pass them on to another service with it. That one's answer would come back with the right value, and Tollgate would hand it to the server it had asked. For that, the server has to name an app the other service knows. So far only whoever made such an app knew its name. Tollgate's own apps and its small server (0117, 0118) are the same for everyone, so anybody can name them.

**So each server has a page that is called like it,** such as `/integrations/callback/bitbucket.org`, and an answer counts only on the page of the server that was asked. The trust core names the page (`connect::page_of`) and compares it (`connect::accept`). No two servers' pages are called the same, whatever their addresses look like. The rules for this kind of sign-in recommend it (RFC 9700, section 4.4). The small server sends people back to Bitbucket's page and to Slack's, and to no other.

**The page they had in common stays for the apps that were registered with it:** those that somebody made at GitLab's, Linear's, Microsoft's or PagerDuty's own cloud. Only these clouds are asked with it, so nobody else waits for an answer there. Tollgate's own apps are registered with pages of their own. The one at Sentry was made before that and got its page on 30 December 2026, before the first release that has it.

**Who made an app on a GitLab server of their own has one thing to do.** When they connect it again, they add the new address to that app, and the page shows it. What is connected goes on as before. docs/STABLE.md allows such a change only for security, and has the changelog say it on top.

**What waits for an answer isn't kept in the session any more.** Tollgate's pages ask for news every few seconds, and each such request writes the whole session back as it was when it began. 0117 kept the question which place is meant away from that, and left the sign-in before it where it was. So now and then somebody came back and Tollgate knew nothing of it, also from GitHub. Everything of this kind now waits in the cache, encrypted, one of a kind for each person and for an hour (`src/actions/unfinished.rs`). An answer counts for the person who started it, in whichever browser they are signed in.

We decided against:

- **Reading from the answer which server it is from** (RFC 9207). It would need no pages, but as far as we can see none of these services says so in its answer.
- **A new page for every sign-in.** The services compare the whole address with those they were told.

No dependency was added, and the database is unchanged.

**Trade-off:** one more address has to be right when somebody registers an app. The page shows it to copy. An operator's app at Bitbucket is told `/integrations/callback/bitbucket.org` on their server.

See THREAT-MODEL.md, T67.

## 0120 A person presses which production a project hears from

**Decided:** December 2026. Changes 0041, 0043, 0044 and 0089.

Since 0117 one press connects Sentry, but then nothing came of it. Which Sentry project, PagerDuty service or Datadog tag belongs to a project could be said only in a terminal, with an ID nobody knows by heart, and nothing checked it. Whoever forgot that the rules have to ask for proposals as well was told nowhere.

**The project's page lists what the service has, and a person presses one.** Tollgate reads the list with the connection that is there, once somebody wants to choose. The one that is called like the project or its repository stands first and is marked, and it is still a person who presses it. What went wrong in somebody else's project would otherwise reach an agent as a task of this one.

**Only what Tollgate can read there is taken.** The press reads what the hourly look would, and says how much there was in the last two weeks. A service often lists more than it lets the account behind the connection read. What it doesn't list is refused, so nobody can name something that isn't theirs to see. A name that hides characters could be read as another one's, so its ID is shown instead.

**The page shows three stops and one next step:** the service is connected, the project's own place there is chosen, and the rules ask for what it leads to. The rules keep their say (0041): before they ask, nothing is proposed, and the page says so. Its button opens them with that kind of proposal turned on, and they apply once somebody approved them. For Sentry it also gives protected tests to whoever writes only tests (0089), because a test can't be proposed where nobody may write one. If the rules list what agents may change, the paths are added there as well, for every agent. The form says each of these before anyone proposes them.

**A version that waits is never passed over.** While one that asks for it waits for approval, the button opens that one, so nobody proposes the same twice. If one waits that changes something else, the form goes on from there: a version that starts from the one in force would take back what the other one changed, once both are approved. Once a version is in force, its page leads back to the projects that hear from there.

**It says when nobody could write what the rules ask for.** The paths that rules give a kind of proposal narrow a run and open nothing (0041). So rules can ask for a regression test and protect every test, and then an agent worked for nothing: the gate refused its change. Now the trust core says beforehand whether such a run would have anywhere to write, and if not, why (`EffectiveScope::closed_to`). The project's page and the proposal name the rules that are in the way and lead to them, and the run is refused before it starts. The core says so only if the patterns leave no doubt, so nothing that could have been written is refused. Tollgate goes on reading and proposing meanwhile, because the rules can change before somebody starts one.

**One press opens nothing but tests.** "Let a test writer in" (0089) made a place for tests of each protected path that kept the tests shut. One that holds more, such as a whole app, would have been opened with all that is in it. Now only paths that hold nothing but tests are moved. Otherwise the page names the path, and a chief engineer decides what in there stays protected.

**"Look now" reads at once** what would be read within the hour. Only one look at a project runs at a time, so nothing is proposed twice, and it reads what the project hears from when it begins. An error Sentry can't show doesn't keep the next one from being read.

**The page says when Tollgate last looked, and what it couldn't read then.** The hourly look failed for nobody to see, and a week without proposals looked like a week without errors. How the last look went is kept in the cache and not in the journal: it decides nothing. It is shown only as long as the project hears from the same places.

**A follow-up asks where the signal came from.** Two weeks after a merge, Tollgate asked the PagerDuty service or Datadog tag the project had by then (0044). Now that another one is a press away, each proposal keeps its own.

**Whoever may connect services may say this,** in the browser and never with an API token. Each change is in the organization's journal, with who made it. That is new for the command as well.

We decided against:

- **Taking the one with the same name by itself.** Two projects can be called the same, and nobody would have said that this one may be read.
- **A field for the ID on the page.** What a service doesn't list, `tollgate:signals` still takes.

No dependency was added. The database gets two columns: what PagerDuty calls a service, because its ID says nothing to anybody, and where a proposal came from. For the proposals there are, that is what their project hears from when the database is upgraded.

**Trade-offs:** at most a thousand of Sentry's projects or PagerDuty's services are listed, and a thousand of Datadog's monitors with one tag are read. Sentry gives the address of the next part of its list beside each part. Tollgate takes only the place in the list from it and asks the server that was connected. With pasted Datadog keys it follows no redirect. What the patterns alone don't show is left to the gate, as before, so a run can still start and have its change refused. Datadog lists the tags of the monitors that are there now, so a tag has to be on a monitor before it can be chosen. Tried only with stand-ins that answer as each service documents.

## 0121 Linear and GitLab know Tollgate

**Decided:** December 2026. Changes 0116.

The owner registered Tollgate with Linear on 29 December 2026 and with GitLab a day later, so its public IDs there ship in `sign_in::BUILT_IN`, as the one at Sentry does (0117). Connecting either is one press now. The apps have no part in anybody's account: each is a name that the service shows when a person is asked to allow Tollgate, and the addresses it sends them back to. Linear made a secret for it as well. Tollgate doesn't need one (PKCE), and nobody read or kept it.

**At Linear it works at `localhost:8000` and at `127.0.0.1:8000`, and at no other address.** Linear compares the whole address, and its page refuses any other port, also on one's own computer. 0116 had only the first of the two.

**At GitLab it works on one's own computer, with any port.** 0116 said that GitLab compares the port. It does at `localhost`, and ignores it at `127.0.0.1`, as the rules for programs on a computer have it (RFC 8252). So whoever uses Tollgate at `localhost` comes back by the number and is passed on, as from PagerDuty and Datadog (0116). An app that somebody made at GitLab themselves goes on with the address it was told (STABLE.md).

**On a server both need an app of its own,** as before. The Integrations page asks for it, instead of sending the person to an error page.

**Each comes back to a page of its own** (0119), as every app that Tollgate comes with does.

**GitLab is asked for `api`,** as a token there had to have it. That lets a program do all that the person may do. GitLab is about to let apps ask for less, and calls that not ready for use yet. Once it is, Tollgate should ask only for repositories, merge requests and issues.

We decided against:

- **More ports at Linear.** Any program can listen on one of them, and each one more is another where the answer to a sign-in could be waited for. Without the value that never left Tollgate it is worth nothing (PKCE), but a person would have allowed something they didn't ask for.
- **A code at GitLab for Tollgates on a server,** as at Sentry (0117). It would save registering an app there. But whoever allows a code that somebody sent them gives that person what they allow. At Sentry that is reading errors, and at GitLab it is writing to every repository. We don't want people to get used to it.

**Seen at the real services:** both pages name Tollgate and say what it asks for. Linear's takes both addresses and refuses others. On 29 December the owner connected their own Linear workspace from `localhost:8000` with one press. GitLab's page takes port 8000 and any other at `127.0.0.1`, and refuses an address with another path. It also names the owner, who added the app. On 30 December the owner connected their own GitLab account from `localhost:8000` with one press. Access ends after a day at Linear, and after two hours at GitLab. Linear's was renewed without a secret on 30 December. GitLab's has been renewed only by a stand-in so far, after its documentation.

No dependency was added, and the database is unchanged.

**Trade-offs:** the apps belong to the owner's accounts at Linear and GitLab. If one is deleted there, the connections made with it stop, and nobody can make a new one until Tollgate ships another. An operator's own `TOLLGATE_LINEAR_APP_ID` or `TOLLGATE_GITLAB_APP_ID` doesn't depend on that, nor does a token. The IDs are public, so another program on the person's computer can ask in Tollgate's name. The guide says to allow Tollgate only right after pressing Connect. A stranger can't do it from afar with a code they send: GitLab lets an app switch codes off, Tollgate's has them off, and GitLab refuses to make one.

See THREAT-MODEL.md, T38 and T65.

## 0122 The sign-in server is online

**Decided:** December 2026. Changes 0118.

The owner set it up on 29 and 30 December 2026. It answers at `https://connect.tollgate-app.workers.dev`, Tollgate is registered at Bitbucket and at Slack, and the address ships in `secret_app::SERVER`. So on a computer of one's own, one press connects Bitbucket and Slack with nothing to set up.

**The address stays.** Every release carries the one it came with, and a sign-in at Bitbucket is renewed only where it was made. If Tollgate gets a domain of its own one day, later releases can name that one, while the server goes on answering here.

**It has a Cloudflare account of its own.** Nothing else runs there. So the address carries no other project's name, and whoever works on another project of the owner's can't reach the secrets.

**The repository names neither app.** Only the secrets have to stay secret, but Atlassian's terms keep an app's credentials out of open source. So both IDs stand in the server's settings, beside the secrets, and a Tollgate calls itself `tollgate` there.

**Bitbucket is asked to show its page every time.** 0118 left open whether it asks a person again who allowed Tollgate before. If it didn't, another program on their computer, or a page that one shows, could get their access unseen. Since the summer of 2026 Bitbucket shows its page at every sign-in, and its makers plan a way for apps to skip it. The server asks for the page with each sign-in (`prompt=consent`).

**Bitbucket changed how it renews.** Since May 2026 each renewal gives a new key for the next one, and the old key ends minutes later. Tollgate already keeps the newest one before it uses the access, and lets only one renewal run at a time (0069).

**Seen with real accounts, on 30 December 2026:** the owner connected Bitbucket and Slack with one press each, through this server. Bitbucket names Tollgate and what it asks for, and its API takes the access. It shows the same page again to a person who allowed Tollgate before. Slack lets them choose the channel and sends them back connected. A person whose browser isn't signed in at Slack has to give the address of their workspace first, which is not its name. The same day Bitbucket's access ran out and was renewed. **Not seen yet:** a change delivered there, and a message in the channel.

**A renewal goes on when its page is closed.** The owner pressed **Check now** for one service after the other. The second press ended the first request in the middle of Bitbucket's renewal. That one was saved just in time. A moment earlier Bitbucket would have ended the old key, and Tollgate would never have kept the new one. So a renewal, also that of a ChatGPT sign-in, is a task of its own now, and no request that ends takes it along.

No dependency was added, and the database is unchanged.

**Trade-offs:** both apps belong to workspaces of the owner's. If one is deleted, its app goes with it, and so does everyone's connection. In 2026 Bitbucket deleted free workspaces that were empty or that nobody had used for six months, so that one holds a copy of the repository and has to be used. Cloudflare calls its free addresses fit for small projects, so a domain of Tollgate's own would be better in the long run.

## 0123 A page shows what each project's agents are given, and a sign says when a change alters it

**Decided:** December 2026.

What an agent does well or badly depends on more than the model: on what it is told, what it can use, what keeps it in and who checks it. People call this its harness. Tollgate had most of it, spread over the rules, the lessons, the security lists and the files of each project, and nobody could see it in one place. The **Harness** page draws it as a road with five stops: told, can use, kept in, checked and learned.

**Which files tell an agent something, the trust core says** (`harness::kind`), by their path alone, in any folder and any letter case: instructions such as `CLAUDE.md`, skills and commands, and an agent's setup, which is its settings, hooks and tool servers. What isn't known in an agent's own folder counts as setup, so a new kind of file is pointed out and not missed.

**What an agent is given depends on how it starts,** so the page shows one way at a time. The core knows the rules of each (`harness::Reader`), after the makers' documentation: Claude Code reads `CLAUDE.md`, what that names after an `@` and `.claude/rules`, and `AGENTS.md` only where there is no `CLAUDE.md`. Codex reads one `AGENTS.md`, Gemini CLI `GEMINI.md`.

**Tried with the real Claude Code on 30 December 2026,** on a made-up project with a word hidden in each file. Started as in a terminal, it knew the words in `CLAUDE.md`, in the file that one names and in `.claude/rules`. Started as the button on a run's page does it, it knew none of them, because Tollgate leaves out what is in the folder there (0115), and neither did the sessions that only read. So the page says so. The sandbox starts it like a terminal does, which wasn't tried by itself. What Codex and Gemini CLI read is taken from their documentation, and hasn't been tried.

**Too long is what the makers call too long.** Claude Code itself warns about a file from 40,000 characters on. Codex stops reading after 32 KiB. The page measures against those and names no number of tokens or dollars, because it would have to guess it.

**Only what is committed on the project's branch counts,** because runs start from there. A folder is read in place, and nothing is written there. For a project on a code host Tollgate fetches the names of the files, without what is in them where the host can leave that out, then the few it reads, and removes them right after. That works the same at every host, with the connection the project has. The page is there at once and the files come after it. With all projects chosen, at most twelve that are on a code host are read.

**A change that touches one of these files says so beside its approval.** Whoever approves it decides what later agents are told, and a line in `CLAUDE.md` is easily taken for documentation. A changed setup is worse: a hook or a tool server starts a program on the computer of whoever opens the project with an agent. The sign names the files and leads to them. It asks for nothing more: rules can already close these files to agents, or ask for more approvals.

We decided against:

- **Showing what the files say.** Whoever may see a project in Tollgate may not be allowed to read its code. Names and lengths are enough here.
- **A box to tick, or one more approval.** People tick what is always there. An organization that wants more says so in its rules.
- **Protecting these files by default.** Teams have agents keep them up to date, and their runs would stop with the next release.
- **Each host's own API for files.** Five of them would have to be kept working, and Git does it already.

No dependency was added, and the database is unchanged.

**Trade-offs:** a file that an instruction file only names, such as `docs/style.md`, isn't marked when a change touches it, because the sign goes by the path alone. Files in subfolders that Claude Code reads once it works there are listed, but not as read at the start. The makers may change what their agents read, and the page would then be wrong until Tollgate follows. In a terminal Claude Code also reads the person's own instructions and settings, which the page doesn't look at.

See THREAT-MODEL.md, T68.

## 0124 The button hands Claude Code the project's own instructions, as text

**Decided:** December 2026. Changes one part of 0115 and of 0123.

Claude Code started with the button on a run's page knew nothing of the project's `CLAUDE.md`. It starts without what is in the folder, because nobody sits beside it to say no to a hook or a tool server (0115). So it worked without the team's own rules, and its change came back for things that were written down. The owner wants it to know them, also at the price of a little more of their plan.

**Tollgate puts the instructions before the task, as text.** Claude Code offers no way to read the instructions of a folder and leave its settings, hooks and servers alone, so its start stays as it was. The trust core gathers what it would have read in a terminal (`harness::sealed`, `Found::handed`): `CLAUDE.md`, what that names after an `@`, and the rules for all paths, or `AGENTS.md` where there is no `CLAUDE.md`. Each file stands there under its name. The text says that the task and what Tollgate says come first, and that no command can be run here, because many such files tell an agent to run the tests.

**They come from the sealed source,** each checked against the seal. What an earlier attempt wrote into a `CLAUDE.md` tells the next attempt nothing, and tells later runs something only once a person approved it and it was merged.

**A file that is too long stays out,** and Claude Code is told to search it for what its task touches. Too long is what the Harness page already calls that: more than 40,000 characters. All of them together may have 100,000, and what doesn't fit in stays out the same way. A whole file of several hundred thousand characters would use up a good part of a plan at every attempt.

**Instructions for a part of the project are named, not given:** a `CLAUDE.md` in a subfolder, and a rule for some paths. Claude Code would load those once it works there. Here it is told to read them before it changes files there.

**Everyone who works like this gets them:** the lead of a team, its agents and a test writer too, also when a terminal started them, because they start the same way. A Claude Code that a person works with in a terminal reads the folder itself, and is handed nothing. Agents that review, explain or prove a change aren't either. They look at the change with fresh eyes.

**Hidden characters are taken out** of what is handed over, as they are from a ticket. A comment in the file stays, since a person sees it there.

**It can be seen.** The run's page names the files above the button, and those that stay out. The Harness page shows the same for the project. The journal of the run records the files and a hash of the text that was given.

We decided against:

- **Letting Claude Code read the folder,** with its settings switched off one by one. A new kind of setting would then be on until Tollgate knows it.
- **Cutting a long file off** where it gets too long. Half a rule can say the opposite, and nobody would see which half was read.
- **Shortening it with a model at the start.** That costs more of the plan, and a person hasn't read what comes out. A shorter file belongs into the project, as a change somebody approves.
- **The skills of the project.** Most of them run commands, which this Claude Code can't.

Tried with a stand-in for Claude Code, on a made-up project, which kept what it was given. Whether changes come back less often because of it hasn't been measured.

No dependency was added, and the database is unchanged.

**Trade-offs:** each start uses up to about 100,000 characters more of the plan. That a file which stays out is searched rests on Claude Code doing as it is told. The makers may change what Claude Code reads by itself, and what is handed over would differ from that until Tollgate follows.

See THREAT-MODEL.md, T64 and T68.

## 0125 Jira is asked as the real Atlassian wants it

**Decided:** December 2026. Changes one part of 0116.

0116 was tried only with a stand-in, and said that nobody knew whether Atlassian's server answers as reported. On 30 December the owner pressed Connect with a real account. Atlassian signed them in and then refused Tollgate, which kept nothing and said so. Its server isn't documented in this, so we read what other people report about it and how other public projects talk to it. Four things were wrong here.

- **Two more permissions:** `read:me` and `read:account`. Without them the server says neither which sites there are nor anything about their issues. With them Tollgate can see whose account it is and what sites it reaches. It keeps only the address of the site.
- **Answers come packed.** Since autumn 2026 the server puts them into `data`, beside notes of its own. Tollgate looked one level too high and would have failed at the next step. It reads both forms.
- **Who wrote an issue** is left out of the server's usual view, also when an app asks for it. Every marked ticket would have waited for a person. Tollgate asks for the fuller view. If the author is still missing, the ticket waits, as before.
- **A site without a Jira** is listed too, once Tollgate may see the account's sites. It is not offered.

**A refusal is logged with its number,** and which question it was the answer to. Until now only the person saw that something was refused, and nobody could tell what. The server's own words still aren't read or kept.

**Jira's tile says what to do if Atlassian's page lists no site.** Someone whose account has no Jira, such as one made for Bitbucket, is stuck on that page, and Tollgate can't say anything there.

The stand-in in the tests now answers as those reports show the real server, and in the older form in one test. No dependency was added, and the database is unchanged.

**Tried again on 30 December,** with this change, the owner's real account connected with one press. Reading, searching and commenting on real issues hasn't been tried yet.

See THREAT-MODEL.md, T65.

## 0126 Claude Code and Anthropic get signs of our own

**Decided:** December 2026. Changes one part of 0048 and of 0049.

0048 drew every service's logo to name it and nothing more. Anthropic's page on legal matters says that its logos may be shown only with its written permission. Tollgate has none, and showed Claude's logo in the app, on the website and in the pictures. The owner decided not to go on with that.

**Claude Code has a small terminal as its sign, and Anthropic its first letter.** Both are drawn here in Tollgate's own colors, and neither looks like the logo. The names stay, because a person has to know which agent is meant. The pictures on the website and in the README were taken again.

Everything else stays as it was, and a project's agent is the same as before. If Anthropic allows it one day, the logo is two drawings away.

**Still open:** whether the other makers ask for the same. Their logos name the services Tollgate connects to, as 0048 says, and their terms haven't been read one by one.

## 0127 A company's own system is a tracker, through its server for AI tools

**Decided:** December 2026. Builds on 0116.

The owner's team keeps its tickets and tasks in a CRM that it built itself, as many companies do. They asked for it to work like Jira does: connect it, see the tasks, start a run from one. Such a system is known to its makers alone, so Tollgate can't have code for each.

**We ask it through its server for AI tools (MCP).** More and more companies give their own system one, so that Claude or ChatGPT can use it. It says what it offers, it has a sign-in where a person allows an app, and it takes new apps in by itself. So one kind of connection, "Your own system", serves all of them, and nothing here names any company.

**No model is asked.** An agent would work out which tool to call from what the tools say about themselves. Tollgate doesn't: that text could tell it anything, and the access is a person's own, with which every tool could be called. Instead the trust core picks (`tracker::lists`):

- a tool counts only if its server says that it only reads, and doesn't say that it destroys something;
- its name has to end in what a task is called (ticket, task, issue, bug, story, todo), beside a word for listing or reading;
- it has to list without anything Tollgate would have to guess, such as a project's ID;
- there has to be a way to read a single one.

What passes is asked for once when the system is connected, kept with the connection, and looked at again daily. A tool that refuses this person is left out.

**The answers are looked through for what a task has anywhere:** an ID, a title, a text, a status, who has it and when it is due, under the names people commonly give them. What can't be read is said. A task that comes without its text starts no run, since an agent would work from a title and nobody would notice.

**Open tasks only.** A status such as done, closed or cancelled takes a task off the list. If a list comes back full, it is asked again for each status that isn't done, because finished ones could have filled it. That is at most eight times.

**The sign-in is believed only on the system's own server.** The system names its own sign-in page, and an address elsewhere could be another service's. The trust core compares the name and the port (`connect::is_on`), also at every renewal. A company whose sign-in is on another server uses a key.

**Tollgate sees what the person who connected it sees.** That is how Jira works here too, but in a company's own system people often see only their own tasks, while someone who leads a team sees all of them. So the page says it beside the button. Everyone who may start runs in the organization chooses from that list.

**A task is chosen from a list,** not by its number: people know a ticket by its title. Beside each stands the last run that started from it. A number can still be typed, also for a task that isn't on the list.

We decided against:

- **A setting for each system,** in which someone maps its fields. Nobody wants to fill that in, and a wrong one is hard to notice.
- **Letting a model make sense of any system.** See above. It would also cost a model call to look at a list.
- **Reading the company's database or an API of its own.** Each would need code of its own, and a database knows nothing about who may see what.
- **Writing back,** such as a comment with the run's link. Tollgate calls only tools that read. Which tool may write what needs a decision of its own.

One organization connects one such system. No dependency was added. The database got one rule: a second one can't be connected.

**Trade-offs:** a system whose tools are called something else isn't understood, and the page then says what it needs. That a tool only reads is the system's own word. Tried with a made-up system on one computer, through its real sign-in and answers. No real one has been connected yet.

See THREAT-MODEL.md, T69.

## 0128 A company's own system has its own name and logo

**Decided:** December 2026. Builds on 0127.

The first thing the owner said about "Your own system" was that it should be clear: their CRM should stand there as an application of its own, like Jira and the others. They were right. Nobody on a team looks for "Your own system", and the address of a server for AI tools is nothing people know.

**The settings of a Tollgate name it:** what people call it, where it is, and a file with its logo (`TOLLGATE_SYSTEM_NAME`, `TOLLGATE_SYSTEM_URL`, `TOLLGATE_SYSTEM_LOGO`). Then its tile has that name and logo, one press goes straight there, and every page and message calls it by its name. Whoever runs Tollgate does this once, as they set an app's ID.

**So no company is named in Tollgate's own code.** A list of systems that we know would need a release for each, and most of them are used by one company alone.

**Its name comes from the settings, never from the system.** One could call itself Jira.

**Named, it is connected at that address alone.** A request that gives another one is led to the same place. A connection to another system from before goes on, and its card shows that server's name.

**A ticket's fingerprint doesn't depend on it.** The record of a run stays as it was when someone changes the name.

**The logo is a file, not an address elsewhere:** nobody's browser asks another server for it. Only a file that is a picture by its name is sent, and only to people who are signed in. A drawing can hold a script, so it is sent with a rule that runs nothing.

We decided against:

- **A form on the Integrations page** for the name and the logo, for now. Most people meet the system when it is connected already, and before that somebody who runs Tollgate has to talk to whoever runs the system anyway. It stays in the plan.

No dependency was added, and the database is unchanged.

**Trade-offs:** one name for the whole Tollgate, also where several organizations share it. It takes a restart.

See THREAT-MODEL.md, T69.

## 0129 A company's own system is a tracker through its API too

**Decided:** December 2026. Extends 0127, which asked such a system only through its server for AI tools, and takes back one thing it decided against.

The owner's CRM lets AI tools in only from a few addresses it knows, and a Tollgate on somebody's own computer isn't one of them. It has an open API as well, which is there for apps of others: any app may sign itself up, a person allows it, and it gets no more than they allowed. Many companies have that and no server for AI tools at all.

0127 decided against an API of a company's own, because each would need code of its own. That is true only of one that nobody described. An API with an OpenAPI description says by itself which requests there are, what they take and where people sign in. So the same kind of connection reads that file, and still nothing here names any company.

**The address decides.** What answers there with an OpenAPI 3 description is an API. Anything else is asked as a server for AI tools, as before. Nobody has to choose.

**The trust core picks as it does for tools (`tracker::lists`).** It gets the requests that only fetch something (`GET`), with the names they have in the description or, without one, by their addresses. No request of another kind is offered to it, and none is ever sent.

**Requests go only to the server that the description is on.** It could name any other, and the person's access would go there. So the first server it names has to be the same one, by the core's own comparison (`connect::is_on`), and so do the pages for the sign-in. A task's ID is put into an address by the core too (`tracker::place`), and one that would lead elsewhere is refused.

**It asks for the permissions to list and read tasks, and no others.** The description says which one each request needs. The person sees exactly those on the system's page.

**A new app signs up at `oauth/register`, beside the other requests.** OpenAPI has no place that says where. This is what most systems call it, and one that has no such place says so before anyone is sent there. Then a key does it.

**What is new comes first.** An API may give its tasks in an order that begins with what nobody touched for years, a page at a time. Tollgate takes up to five pages for each status that isn't done. If there are more, it also asks for what changed in the last 30 days, where the API can say that. The page says when these aren't all.

**What isn't known isn't claimed.** Many APIs give the number of the person who has a task, and not the name. Then the list says that somebody has it. It says that nobody does only if the system says so.

We decided against:

- **Asking for a name to each number.** It needs another permission, to read people.
- **Sending anything but `GET`.** A search sent as `POST` can't be told from something that changes a task.
- **Following a description to another server.** A company whose API is on another server than its description can put the file on that one too.
- **Keeping the description.** It is read again at every check, so a list that comes later, such as one of tickets, shows up by itself.

No dependency was added, and the database is unchanged. What was connected before goes on.

**Trade-offs:** that a `GET` only reads is the custom of the web and the system's own doing. An API that isn't described, or whose description can be read only by people who are signed in, can't be connected. Tried with a made-up system on one computer, with 2,500 tasks, through its real sign-in and answers. No real one has been connected yet.

See THREAT-MODEL.md, T69.

## 0130 One press has Claude Code work out how a project is checked

**Decided:** December 2026. Extends 0085. Takes back one sentence of 0086, that Tollgate never starts Claude Code, which 0115 had already done for runs.

The page that adds a project asks for the command that checks a change and for the image it runs in. The owner of this Tollgate pasted that form and asked why they have to guess, when an agent could read the repository and its CI. The skill of 0085 does that, but in a terminal, and only for a folder on the computer. The form itself had guessed `npm test` for a Flutter app, because there was a `package.json` beside it.

**One press, for a repository on a code host too.** Once the page has found the repository, **Let Claude fill this in** is the first choice, and the form is the second. It works for a folder and for a repository on a code host that is connected, which needs no clone.

**Claude Code only reads.** Tollgate lays out a copy of what is committed on the branch, without `.git`, and starts the person's own Claude Code in it with `Read`, `Grep` and `Glob` and nothing else, as a guide does (0072). What it has to find out is the same text as in the skill, cut out of that file, so the two can't drift apart.

**It answers, and Tollgate does the rest.** The answer is the file of the skill with one project in it, read as strictly. Tollgate builds the image, runs the checks and breaks the code, all as before. If something doesn't pass, what was printed goes back to Claude Code. It has three answers in all. The skill allows five, but there a person watches.

**What comes of it is a suggestion.** It waits on the Projects page to be read, and only a person adds it. One that still fails after three answers waits there as well, with what failed and a button to go on.

**It outlives the page.** A program of its own does the work, as for the button that starts a run (0115). The Projects page shows what Claude Code reads, which step Tollgate is at and which answer this is. **Stop** ends it.

**One at a time.** Two sets of checks at once slow each other down until both run out of time.

**A wrong guess is worse than none.** Tollgate now knows a Flutter app by its `pubspec.yaml`, and says that it has no guess for it.

**The page about models says that a Claude plan needs nothing there.** People looked for their own Claude Code among the API keys.

We decided against:

- **Filling in the form with the answer.** A form has one check and no room for services, for what to watch out for, or for how the try went. The suggestion's card has all that.
- **Letting Claude Code try the checks itself.** It would need to run commands outside the sandbox with nobody beside it.
- **Asking Claude Code for each project of a folder at once.** How projects fit together, and which comes first, is a talk with the owner. The skill in the terminal stays for that.

It follows the rule for adding projects (0060): someone alone, on a Tollgate where nobody else has an account, whose rules allow Claude Code on their computer. No dependency was added.

**Trade-offs:** a team on a server still fills in the form, and other agents than Claude Code can't do this yet. Reading and trying takes from minutes to an hour, on the person's plan. It was tried with a stand-in for Claude Code.

See THREAT-MODEL.md, T70.

## 0131 Your own Claude Code can analyze

**Decided:** December 2026. Takes back one sentence of 0059, that Claude Code on the person's own computer can't analyze.

The owner of this Tollgate wanted their public home page checked, and only a report of what is wrong. That is what analyze mode is for. But 0059 kept it from the one agent they have: at that time a session could hand back nothing but a change. Since 0115 its last words come back too.

**It can only read.** Tollgate starts it with `Read`, `Grep` and `Glob` and nothing else, as it does for a guide (0072) and for a team's lead. So it can neither change a file nor run a command, and it is told so.

**It works by itself.** There is no change to work on together, so the form offers no choice, and the command in a terminal needs nobody beside it either. What it says last is the report. It is told that whoever asked reads only that.

**The trust core still holds it to reading.** `scope::inspect` takes every changed file in analyze mode as a violation. A report beside a change is refused before it is handed over, and once more on the seal if it is handed over all the same. The next start puts the files back.

**No words are no report.** Then the run stays open, and says so.

**`own_computer::may_run` asks only whether the rules allow it.** Reading the code outside the sandbox is what the rule is about, and that is the same in every mode. Studies aren't touched: the agent they name still has to be one of the sandbox's.

Two more things stood in the way:

- **Start from is filled in.** The field was empty and said "The default branch", though Tollgate knew that this project's is `develop`. It is sent as if it had been typed, so the run says which branch it started from.
- **An open page notices an update.** A page that asks for news by itself is answered with "there is a new version" from then on, and Inertia doesn't load that for a request in the background. The page stood still and looked fine. It now loads itself again. If something was typed there, or it did so within the last minute, it shows a line with a button instead.

We decided against:

- **A choice between working by itself and in a terminal.** Questions about the code are asked in Claude Code itself, without a run.
- **Tables in a report.** The page lays out titles, lists and code of what an AI wrote, and no tables, so the report is asked for that way.

No dependency was added, and the database is unchanged.

**Trade-offs:** it reads code and never sees the page as a visitor does. Nobody gets a message when a report is ready. The real Claude Code did its first such run on the same day: a report of 14 mistakes in under four minutes, each with its file and line. Seven of them were looked up in the code, and all seven are there.

See THREAT-MODEL.md, T33.

## 0132 Nobody waits at the button until the code is there

**Decided:** December 2026.

**Start run** stood for 26 seconds on a project with 34,000 files, and looked stuck. The page waited up to 20 seconds until the source of a run for one's own computer was sealed, and then 6 more for Claude Code to begin, which it can't before that. On a slower line the page would have given up on its answer after 30.

**It waits two seconds for the source.** That of a small project is sealed by then, and its page opens with Claude Code at work, as before. What takes longer goes on beside the page. It is the same for a change that is sent back and for a study.

**It then waits one second for the program,** if there is no source yet. That is enough to see one that ends at once, and to say so. The program itself waits for the source and begins by itself.

**The page says which of the two it is:** "Claude Code is at work" or "Claude Code begins by itself as soon as Tollgate has the code".

**An attempt that the rules start after failed checks still waits 20 seconds.** No page waits for that one, and the terminal that handed the last attempt over offers the next.

We decided against:

- **Waiting for nothing at all.** The page of a small project would open on a run that has no source for a moment, and a command in a terminal would find none waiting.

No dependency was added, and the database is unchanged.

**Trade-offs:** fetching the code of a big project still takes its minute, and each run fetches it again.

## 0133 A run starts from a report

**Decided:** December 2026.

A run that only analyzes ends in a report, such as 14 mistakes on a page. To have some of them fixed, its owner had to copy them into a new run by hand. And the setup list said "Approve your first change" with the button "Read the change", though a report changes nothing.

**A person ticks points in the report and starts one run for them.** Each point can get a note, and there is room for what goes for all of them. The form of the next run opens with the task written: the ticked points word for word, the notes, and that the agent looks each point up first and leaves alone what isn't true. The person reads it, changes what they like and presses **Start run**.

**The report says which of its points have a run,** and how each run stands. A change that was sent back shows its latest attempt, and a task that was tried again shows the run that does. The run says which report and which points it came from, and its journal does too (`run.from_report`).

**Points are what the report numbers:** titles, lines in bold or a list, whichever it uses (`src/actions/reports.rs`). Claude Code is now asked for one numbered title for each point. A report without numbers starts a run as a whole.

**A point that already has a run isn't ticked by "Tick all",** or two runs would change the same lines. A person may still tick it by hand.

**What a reader wouldn't see is taken out and shown.** A report is an agent's words about code that anyone may have written, so it is read like a ticket.

**Notes stay in the browser tab until the run starts.** They aren't in the address, which ends up in a browser's history and a server's log.

**The setup list looks at what is there.** A change that waits comes first, then one that is being made, then a report. Without any of them it leads to a new run.

We decided against:

- **Starting runs by itself for everything a report found.** A person decides which points are true and worth it.
- **One run for each point.** Points on one page often touch the same file. Whoever wants several runs ticks and starts several times.

No dependency was added. A run has two new columns: the run whose report it came from, and the points.

**Trade-offs:** a point is known by its place in the report, which never changes once it is there. The agent that fixes gets the points and not the rest of the report. If its change is delivered, the report says "is done", and nobody looked again whether the point is really gone.

See THREAT-MODEL.md, T71.

## 0134 A company's people sign in with Microsoft

**Decided:** December 2026.

Many companies already have an account for each person: the one for Outlook and Teams. Tollgate could use an identity provider, but only with ten settings in a file, and with roles taken from the provider's groups. Microsoft's answer there names no groups and doesn't say whether an address was checked, so for Microsoft that way let nobody in.

**A chief engineer sets it up on a page,** under **People** or **Integrations**. The page says what to press at Microsoft and gives each value to copy. It asks for two things back: an email address of the company, from which Tollgate finds the company at Microsoft, and the ID that Tollgate got there.

**There is no secret.** The company registers Tollgate in its own Microsoft, for its own people only. Microsoft posts a signed answer that says who someone is, and Tollgate checks the signature. It asks for no access to mail, files or anything else.

**Nobody sees the button before it worked once.** Whoever set it up signs in there first and comes back to the page.

**Two people choose the app, once several work here.** Whoever owns an app at Microsoft can get answers for it about anyone who uses it. A chief engineer who named an app of their own could so come in as the second person everything else waits for. So a second person who approves rules agrees to the app, and reads first where to look up its owners. One person alone names it alone, as with rules.

**Another app changes nothing until it holds.** The one before lets people in until somebody tried the new one and, where it takes two, a second person agreed. A mistyped ID would otherwise lock out everyone at once.

**Microsoft says who someone is, and a person says what they may do.** Someone new sees only a page that tells them who can give them a role. That person sees them on the dashboard and under **People**. The rule about two people stays: once several work here, a role with a say needs a second person, who tells the newcomer a code. Someone from another company, whom the company's Microsoft knows as a guest, is marked as one to both.

**A person is known by the ID that Microsoft gave them in the company, never by an address.** Microsoft says itself that an address may change hands. So an account with the same address isn't opened. Its owner logs in with the password and connects Microsoft from inside, with that password once more. From then on the password opens nothing. If the company gives the address of someone who left to someone new, they get an account of their own.

**Microsoft vouches for 12 hours** (`TOLLGATE_SSO_HOURS`, as for other providers). Then it is asked again, which most people don't notice. Whoever's account was closed there is out by then, and their tokens end 30 days after they last signed in.

**The answer is read in two steps.** It comes from another site, so the browser sends no cookie with it, and Tollgate can't know whose browser it is. It checks the signature, puts the answer away for two minutes under a random key, and sends the browser to a page of Tollgate's own. That one has the cookie, and takes the answer only for the attempt that this browser began.

**It speaks for one organization.** Whoever looks after a company's Microsoft could come in as anyone connected. So nobody connects who belongs to another organization as well, nobody who comes in that way joins another one, and nobody gets a role here with an account that is in another one by now.

**Turning it off locks nobody in charge out.** The page says before who goes back to their password and who is out. A password returns only to those Microsoft vouched for within the hours, so a closed account doesn't come back that way. If no chief engineer had a password, it stays on.

With `TOLLGATE_PASSWORD_SIGN_IN=false`, nobody new gets a password once a chief engineer is connected. Whoever has one and isn't connected yet keeps it, because it is their only way in. The login page stops asking for passwords when nobody needs theirs any more. If Microsoft is down, whoever runs Tollgate gives somebody a password with `./tollgate tollgate:reset-password <email> --without-microsoft`. An identity provider in the settings comes first, and works as before.

We decided against:

- **Finding a person by their address,** which is how someone else's account gets opened.
- **Letting everyone of the company in with a role of its own.** A company's Microsoft has interns, suppliers and shared mailboxes too.
- **One app of ours for all companies.** Then every Tollgate would depend on us, and Microsoft shows a warning for apps whose maker it hasn't checked. It would save the registration, so it may come later.
- **Roles from groups at Microsoft.** It takes more rights there, and an administrator of the company's Microsoft could then make themselves a chief engineer here.

No dependency was added. There are two new tables: the company's Microsoft, and people who wait for a role.

**Trade-offs:** each company registers Tollgate once, which takes a few minutes and somebody who may do that. Microsoft sends people back only to `https` or to `localhost`, so a team needs a server with a domain. Nobody gets a message when someone new waits. Microsoft's clouds for governments and for China aren't supported. It was tried with a stand-in for Microsoft that signs its answers in a real browser, and with no real company yet.

See THREAT-MODEL.md, T72.

## 0135 A company's developers sign in with GitHub

**Decided:** December 2026.

Not every company has Microsoft 365, and developers are at GitHub all day. Whoever is a member of the company's organization there is already known to it. So GitHub is a second company account to come in with, beside Microsoft or instead of it.

**The rules are those of 0134.** Nobody sees the button before it worked once. Two people choose the app, once several work here. Another app changes nothing until it holds. GitHub says who someone is, and a person gives the role. An address never opens an account. It speaks for one organization, holds for 12 hours, and turning it off locks nobody in charge out. The trust core has these rules once, for both (`vouching`), and what a service has to answer in a module of its own (`microsoft`, `github`).

**GitHub makes the app, so nobody copies anything.** The person types the name of their organization, which Tollgate often knows already from the repositories. Then they press three green buttons at GitHub, one after another: create the app, install it, authorize it. GitHub hands the app's ID and secret to Tollgate directly.

**It is an app of its own,** and not the one Tollgate reads repositories with. That one sees code, and nobody should have to weigh both at once. This one sees who is a member and their email address. It is private to the organization, sends no events, and Tollgate throws away the private key GitHub makes with it. The secret is kept encrypted.

**Tollgate asks at every sign-in whether they are a member.** At GitHub an app stays allowed after somebody left the organization, so being allowed proves nothing. Tollgate asks who they are, whether they are an active member of the one organization, and which address is their confirmed main one. Then it gives the access back. It keeps no key that works for anyone's account.

**A person is their number at GitHub, and so is the organization.** Names there can be changed and then taken by someone else. A company that renames its organization stays in, and whoever takes the old name isn't let in. Tollgate looks up by the number what the organization is called now before it asks about anyone, so a stranger with the old name shuts nobody out either.

**An app goes with whoever asked for it.** If they are removed or lose their say before a second person agreed, nobody can agree to it anymore, and someone in charge asks again. Whoever agrees is also told when the app belongs to another organization than the repositories come from.

**Turning a service off makes no session last longer.** Whoever came through it has a password again, but the session it opened still ends after 12 hours. They may have left the company meanwhile.

**Only asking keeps a service from nobody for good.** One organization of a Tollgate can have it. One that asked and never finished makes room after a day.

**The browser that began is the only one that can finish.** The answer comes back with a value that only this browser's session knows, and the code in it can be used only together with a second one that never left the server (PKCE).

**Someone comes in one way.** Whoever signs in with Microsoft isn't let in by GitHub as well, and the other way round. Otherwise the weaker of the two would decide.

We decided against:

- **An OAuth app.** It takes an ID and a secret to copy, and its smallest right to read memberships covers every organization a person is in.
- **The app that reads the repositories.** See above.
- **Roles from GitHub's teams.** An owner at GitHub could then make themselves a chief engineer here.
- **Personal accounts.** Without an organization there is nobody who says who belongs. One person alone has a password and a second step.

The table for the company's Microsoft is now one for both, and what was in it moved over. No dependency was added.

**Trade-offs:** whoever owns the organization at GitHub can come in as anyone connected, as with Microsoft. It takes an owner there to set it up. The app is made for one address, so a Tollgate that moves to a server needs a new one, and the page says so. A company with a GitHub server of its own isn't supported yet. It was tried with a stand-in for GitHub in a real browser, and with no real organization yet.

See THREAT-MODEL.md, T73.

## 0136 From a wish to tasks

**Decided:** January 2027.

A run is one change to one project. A client's wish is neither: it is a few sentences that touch several projects, leave questions open and are often too big for one go. Until now a person had to take it apart by hand before Tollgate could help. The owner of a company with four projects asked for that step. It was tried by hand on six wishes first, five of them for features that were finished long ago. The agent named the right projects for four of those five, and missed about a third of what the finished features had needed. Of 62 things it said about the code, none was wrong. So its plan is a good start and never the last word.

**An agent reads, and a person decides.** Someone writes the wish, adds the files it speaks of and ticks the projects. An agent that can change nothing reads them all at once. It answers with a plan: what the first version does, what only a person can answer, one task after another for the projects that have to change, what a person must do by hand, and everything that can come later. The person corrects the plan and says yes. Nothing starts before that.

**A big wish is cut first.** The agent looks for the smallest version that is really useful. Everything else the wish asks for stands under what comes later, and each piece there can be added with one press. Nothing the wish asks for may be missing from both.

**Correcting is quicker than writing.** The agent marks its own choice for each question, and another answer is one press. A task is taken out with its tick. A note goes to every task. None of that needs the agent again: the trust core writes the tasks from the plan and what the person chose. If more is wrong, the agent reads again with the corrections, and the plan that was there stays until the new one is.

**A yes starts tasks, and approves none.** Each task becomes an ordinary run of whoever said yes, under its project's own rules, with its own checks and its own approval. A task starts once the ones it builds on are merged, so it finds their code. Two tasks of one project are never at work at once. `serve` looks every minute, as it does for marked tickets (0066), and `tollgate:start-wish-tasks` does the same. When it is a task's turn, it checks again that its person may still start runs there. What doesn't start says why on the page and waits for a person. That is no change to 0011: Tollgate merges nothing.

**A yes is to the plan its person read.** The page sends the SHA-256 of the plan it shows along with the yes. If the agent has read again meanwhile, in another window or for someone else, the yes is refused and the page shows the new plan. An agent that comes back late, after its reading was given up, changes nothing.

**The trust core reads the plan** as strictly as every other answer (`wish`). It names only projects the agent was given, and a task can wait only for one before it, so a plan has no circles. What a reader wouldn't see is taken out. The places it names in the code are shown only if they are there.

**It works as studies do (0085).** On a Tollgate that one person has to themselves, their own Claude Code reads, started with one press and watched on the page (0130). On a server it is the agent the rules name for studies, in the sandbox.

**Files stay here.** A file someone adds is kept beside Tollgate's own, given to the agent that reads, and deleted once the tasks start. Text, pictures and PDFs can be read. The agent that does a task never sees them, so the plan has to say what it needs from them. If the wish speaks of a file that nobody added, the page asks for it first, and the agent says so as well.

**Who sees it.** A wish says something about every project it read, so only someone who sees them all sees it. A task's text is seen by whoever sees that project. So where only some people may know of another project, the trust core writes "[another project]" in place of its name, wherever the plan says it, and leaves out the wish itself. Such a name can still be guessed from what a task is about.

We decided against:

- **Starting all runs at once,** each waiting to be merged (0060). A task that builds on another would be written without its code.
- **Going on without the plan's yes.** The trials had missed too much for that.
- **A list of tickets of our own.** Tollgate reads the trackers a company has, and a wish can come from one.

No dependency was added. There are two new tables, for wishes and their tasks.

**Trade-offs:** a plan costs minutes of someone's plan at Claude, and more for more projects. Word and Excel files have to be saved as PDF. The agent of a task sees one project, so what two projects agree on stands only in the words of the plan. A task that was declined holds up those behind it until a person tries it again or goes on without it.

See THREAT-MODEL.md, T74.

## 0137 A wish starts from a ticket

**Decided:** January 2027.

The owner sent a first wish and asked why it couldn't come from Jira or from their own system. It could, behind a small link and by typing a number nobody knows by heart. What a company wants done already stands in its tracker, so the form begins there.

**Where it comes from is the first question.** One's own words or a tracker, each a large button with its logo. A tracker shows its open tickets, the last changed first, with who has them and which already have a run. One press fills in what the ticket says. Starting a run asks the same way, so there is one thing to learn.

**A tracker that isn't connected is offered too,** with its own way to connect it. Whoever may connect services goes there, allows Tollgate and is back at the form. Everyone else reads who can do it. What was typed and ticked is kept in the browser's tab until the wish is sent, and never on the server. Files have to be attached again, and the page says which.

**Nobody's words are overwritten.** If someone has written something and then picks a ticket, the page asks whether to add the ticket's words or to replace theirs, and sends nothing before they say.

**Not everybody sees all of Jira.** Tollgate sees there what the person who connected it sees, and that is often a chief engineer with access to the management's and the personnel department's tickets too. On GitHub and GitLab the list is the project's own repository, which everyone who sees the project may know. Jira and Linear have no such tie. So whoever may connect services sees everything that is open, and the others see only the Jira projects and Linear teams that work they may see has already come from: a run, a wish or a place where marked tickets are looked for. The list says so. A ticket elsewhere is still loaded by its number, as before.

**A ticket can be added to a wish that has a plan.** The agent then plans again with it. It is kept as one of the wish's files, so the limits and the deletion of files hold for it. It holds only what a reader sees in the ticket, and the page shows what was hidden.

**What goes to the agent is what the person saw.** The page sends the ticket's SHA-256 along. Tollgate reads the ticket again, and if it has changed, it asks the person to look once more. That is the rule for runs, and now it holds here.

We decided against:

- **A copy of the tickets here.** They would be old at once, and a second place that knows what a company plans. Each look asks the tracker.
- **A search at the tracker.** The list holds the 100 that changed last, and the field above it looks through those. A number finds the rest.
- **Keeping half a wish on the server.** It would need an owner, a page and a day on which it is deleted.

No dependency and no table was added.

**Trade-offs:** a list takes a second or two to come, because it is asked for each time. Where no work has come from Jira yet, only whoever may connect services sees a list. Choosing on the Integrations page which Jira projects everyone may see would be better, and is still to do. It was tried with made-up trackers, and not yet with a real Jira.

See THREAT-MODEL.md, T75.

## 0138 Two clearer pages about agents, and a run that shortens instructions

**Decided:** January 2027. Replaces the five signs of 0123 and the road in WebGL of 0114 on a run's page. What they are made from stays as it was.

The owner said that two things weren't clear: what an agent gets, and how several agents work on one task. Both pages showed everything at once, and left it to the reader to find out what mattered. They saw a sketch of each that they could press, and said yes to both.

**Four questions instead of five signs.** What does it read, what can it do, what is closed to it, who checks it. A question is something a person has; "Told" and "Kept in" had to be learned first. Each answer is one sentence with at most one thing to fix, and everything else is a press away. Above them stands whether the project is ready. The menu says **Agents**, since few people know what a harness is. The address stays `/harness`.

**What is wrong has a button.** The page used to say that a file is too long, and how to split it. That is an afternoon's work, and the file stayed as it was. Now a run does it, and a person approves the result.

**Tollgate moves the old text, and the agent writes only the new one.** Claude Code started by the button has nothing that runs a command, so it would have to write hundreds of thousands of characters again to move them, and could change some on the way. So the trust core moves them before the agent starts: `CLAUDE.md` becomes `CLAUDE-in-full.md`, in the same folder, where links from it still lead somewhere and where no agent reads it at its start. That is a change like any other, which the run's agent goes on from, wherever it works. It writes what every task needs, and for the rest the headings to search for.

**Such a run can change two files,** whatever else the rules allow, and only if they allow those two. It has no test writer, no team and no "only analyze". If the agent writes no new file, the run fails.

**The page says what the trust core can prove.** It compares the old text with the kept one. If they are the same, it says that nothing is lost, and shows the new text without hundreds of red lines above it. If they aren't, it says so and shows all of them. Git's own text always shows everything. Whether the new text names all that matters can't be proven, and the page doesn't say that it does.

**The run's road became part of the page.** In WebGL it was pretty and hard to read: yards, desks, an arch and a hall, with the words far away from them. Now it is a row of figures with a name and what they do, and one truck. Beside it stands what each one told the next, out of the journal, the plan, the checks and what the agents themselves said. An agent's own words are marked as such by a note that what really changed is below. Words that Tollgate writes for somebody are in the third person. The moments and the stories of 0114 stay, and the dashboard and the website keep their roads.

**A made-up task can be played on the Agents page,** because most people have no run with a team to look at when they ask what one is. It goes the way a real one does, and a test holds it to that: a mistake that a checker finds goes to the person, never straight back to the coder.

We decided against:

- **An agent that shortens without a person,** each time a file grows too long. Every later agent goes by that text.
- **Splitting the file into many, or into skills.** That is better for some projects, and it is a decision about how a team works. The short file and the headings help at once and can be undone.
- **Measuring whether the shorter file helps.** It needs old tasks to be done again with both, which takes hours on a project with slow checks. It stays open in V45.
- **Two roads to choose from on a run's page.** Nobody would know which one to look at.

No dependency and no table was added. A run has one column more, for the file it shortens.

**Trade-offs:** to shorten a file a second time, the earlier `-in-full` file has to be renamed first. Files that an instruction file only names are not shortened, nor are those in a folder of rules. The run's road shows one truck, and parts that are on their way at the same time are "2 parts" on it. It was tried with made-up projects and agents, and not yet with the real Claude Code on a file that is too long.

See THREAT-MODEL.md, T76.
