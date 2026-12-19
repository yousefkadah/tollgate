# Architecture

Tollgate has three parts: a **control plane** where people set rules and approve changes, **workers** that run agents in sandboxes, and a dependency-free **trust core** that both use to decide what is acceptable.

```mermaid
flowchart TB
    subgraph People
        CE[Chief engineer]
        ENG[Engineers]
    end
    subgraph Tools
        TRK[Jira, GitHub Issues, GitLab, Linear]
        HOST[GitHub, GitLab, Azure DevOps, Bitbucket]
        CI[CLI, CI, other services]
    end
    subgraph ControlPlane[Control plane: Laravel Rust app]
        UI[Rules console and approvals, browser session only]
        API[API, bearer tokens: submit and read only]
        WF[Run workflow]
        DB[(Postgres or SQLite: rules, runs, chained events, approvals)]
    end
    subgraph Worker
        CORE[tollgate-core]
        SB1[Agent sandbox]
        SB2[Verification sandbox, no network]
        PX[Relay to the model gateway]
    end
    CE --> UI
    ENG --> UI
    CI --> API
    TRK --> WF
    UI --> WF
    API --> WF
    WF --> DB
    WF --> CORE
    CORE --> SB1
    CORE --> SB2
    SB1 --> PX
    PX --> API
    API --> MP[Model provider]
    WF --> HOST
```

## Components

| Component | Where | Responsibility |
| --- | --- | --- |
| Trust core | `crates/tollgate-core` | Paths and patterns, scope rules, manifests and diffs, scope checks, candidate and approval binding, hash-chained journal, sealing, sandbox drivers (Docker; local for development), agent adapters (headless CLIs, ACP), what the model gateway may forward, exact patches, bundles that carry trees to and from workers, and independent verification. No third-party crates. |
| Control plane | repo root (`src/`, `resources/js/`) | Organizations and roles, rule versions, projects, runs, approvals, API tokens, integrations, the run workflow, the console UI (Inertia + React) |
| Worker | Same binary today (queue workers); separate machines in V2 | Executes workflow steps that touch source code and sandboxes |
| Agent sandbox | Docker, under runc, gVisor or Kata Containers; E2B planned for V2 | Runs Claude Code, Codex, Gemini CLI or any ACP agent with only the access the rules allow |
| Verification sandbox | Same drivers, always without network | Reruns the base branch's checks on the patched sealed tree |
| Model gateway | Control plane | Lets the agent reach only its routed model, with a per-run token in place of the provider key, and refuses tools that run at the provider (the trust core's `gateway` decides); meters and logs every request. Speaks Anthropic's, OpenAI's and Google's APIs. A relay on the run's own Docker network is the agent's only way to it (decisions 0014, 0025) |

## Run lifecycle

| Step | What happens | Recorded in the journal |
| --- | --- | --- |
| Admit | A ticket arrives from a tracker, the console or the API. Hidden text is flagged. | Ticket source, requester |
| Resolve rules | Org, team and repo rule versions combine; lower levels can only tighten | Rule version ids and fingerprint |
| Seal | The base commit is exported; selected uncommitted changes applied; manifest and tree hash recorded | Base commit, tree hash |
| Route and reserve | Cheapest model route allowed for the repo's data class; budget reserved atomically | Route, rejected routes and why, reservation |
| Execute | Agent runs in the sandbox. Protected paths mounted read-only, egress closed except the model proxy, timeout enforced. | Agent and image digest, duration, usage |
| Scope check | Manifest diff of sealed tree vs work tree, checked against the rules | Changed paths, violations |
| Verify | Patch applied to a fresh copy of the sealed tree; required checks run in a new sandbox without network | Report hash, per-check results |
| Approve | Human types the confirmation code for the candidate hash | Approver, candidate hash |
| Deliver | Candidate recomputed from stored artifacts; must match the approval; draft PR or MR opened | PR link, commit |
| Settle | Actual spend recorded; evidence statement signed | Spend, evidence digest |

## Running an agent

Agents run inside the sandbox in one of two ways (`crates/tollgate-core/src/agent/`, DECISIONS.md, 0008):

| Kind | How it runs | What comes back |
| --- | --- | --- |
| Headless CLI: Claude Code, Codex CLI, Gemini CLI | A fixed command line, the task on stdin, then the CLI runs until it exits | Final message, error and token usage from the CLI's JSON output |
| Any ACP agent | JSON-RPC 2.0 over the agent's stdin and stdout: `initialize`, `session/new`, the routed model through `session/set_config_option` if the agent offers it, one `session/prompt`. Permission requests are granted once; file-system and terminal requests are refused, because they would run on the host | The agent's message chunks; no token usage |

Each agent holds one secret, the routed model's key. What an agent reports about itself is its own claim; the scope check and verification decide whether its change is acceptable.

## Trust boundaries

1. **Agents are untrusted.** Everything they produce is data until scope check, verification and a human approval say otherwise. They never hold push, deploy or long-lived credentials.
2. **Repository content is untrusted.** Tickets, issues, PR titles, comments, `AGENTS.md` and config files can carry injected instructions. Rules come from the org console and the base branch only, never from the candidate branch.
3. **API tokens are not people.** Tokens can submit runs and read status. Approvals, rule changes and integration secrets require a browser session with a human role.
4. **The control plane is a high-value target.** It holds repo access and model keys for a whole company, so integration tokens are encrypted at rest and every state change is in the chained journal.

## Candidate hash

Approval is bound to a single hash over:

- base commit
- sealed tree hash
- patch digest
- verification report hash
- rule fingerprint
- agent identity
- requester

See `crates/tollgate-core/src/candidate.rs`. Delivery rebuilds the candidate from stored artifacts and refuses to deliver if the hash changed.

## Laravel Rust notes

The app uses Laravel Rust 0.x (public beta, Rust 1.99+). Before writing app code, read the version-matched docs as described in `AGENTS.md`. APIs this design relies on, all confirmed in the framework docs:

- Durable workflows: `run.step(...)`, `run.wait_for(token)` and `workflow::resume`
- Blocking work: `task::spawn_blocking`
- Stateless auth: `RequestGuard` for API tokens
- Secrets on models: `Encrypted<String>`
- Authorization: `#[policy]`
