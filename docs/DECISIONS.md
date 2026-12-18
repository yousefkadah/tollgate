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

Git runs with the caller's `GIT_*` variables removed, replace objects and fsmonitor off, and only read-only plumbing, so no hook, filter or helper runs. Paths must be clean UTF-8 with no `.git` segment in any case; submodules and unusual file modes are refused for now. Named uncommitted paths must be files, may not pass through a symlink, and may not be under `.git` or `.tollgate`.

**Trade-off:** a few more lines than piping `git archive` into `tar`, and no dependence on how the host's `tar` treats symlinks and absolute paths.

## 0007 Docker sandbox defaults

**Decided:** December 2026.

- **User:** the agent runs as the owner of its work tree, so it can write where the rules allow. The driver refuses a work tree owned by root, so agents never run as root.
- **Secrets:** values reach the container through the Docker client's own environment, named with `--env NAME`, so they never appear on a command line or in process lists. Secret names the client itself reads (`DOCKER_*`, `HOME`, `PATH`, proxy and TLS variables) are refused. The client otherwise starts with an empty environment apart from `PATH`, `HOME` and `DOCKER_*`.
- **Protected paths:** each protected directory is bind-mounted read-only as a whole, and each protected file outside one. Symlinks are never mounted, because Docker would mount their host targets. Protected files the agent creates later can't be pre-mounted; the scope check catches those.
- **Mount syntax:** `--mount` values are CSV, so every field is quoted. A path containing a comma can't add mount options.
- **Also always on:** `--init`, `--log-driver none` (agent output stays off the daemon's disk), no swap, `noexec` on `/tmp`, and `docker rm --force` after every run, so no work tree stays mounted after a kill.
- **Tests:** they use `busybox` pinned by digest. Without Docker they skip, so contributors can run the suite anywhere; CI sets `TOLLGATE_REQUIRE_DOCKER=1` so a missing Docker fails the build instead.

## 0008 Agent adapters: fixed command lines, the task on stdin, the sandbox as the boundary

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
