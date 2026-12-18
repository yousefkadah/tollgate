# Tollgate

**Let AI agents write code under your rules, and prove every change before it merges.**

Tollgate is an open-source control plane for AI coding agents. A chief engineer sets one set of rules for every agent and repository. Tollgate then runs each agent in a sandbox under those rules, verifies its work independently, and delivers only the exact diff a human approved.

> **Status: early development.** Built and tested so far: the trust core (milestone 1), sealing and the Docker sandbox (milestone 2, with agent adapters in progress), independent verification (milestone 3), the control plane with its rules console, approvals and run workflow (milestone 4), and integrations (milestone 5): GitHub and GitLab delivery as draft pull or merge requests, tickets from GitHub, GitLab, Jira and Linear, and single sign-on through OpenID Connect, and budgets and model routing (milestone 6): each run takes the cheapest model route its rules allow, holds budget against a monthly limit, and reaches its model only through Tollgate's gateway, on a network with no other way out. Evidence and observability (milestone 7): every delivered change gets a signed in-toto statement, agent runs and model calls are traced as OpenTelemetry GenAI spans, and a metrics page shows what the gate did. Integrations and model providers are tested against faked APIs, not yet against live services. Hardening and the first release are next. See [docs/PLAN.md](docs/PLAN.md). Not ready for production use.

## Why

AI agents made writing code faster but trusting it slower. Review queues grow, reviewers can't tell which changes need scrutiny, and agents have been caught editing tests to make them pass. The platforms that run agents govern them only inside their own product.

Tollgate is a neutral layer that works across code hosts and agents, and you run it on your own servers.

## How it works

1. **Rules.** Org, team and repo rules set writable and protected paths, allowed agents and models, budgets and required checks. Lower levels can only tighten.
2. **Seal.** The exact source the agent starts from is recorded and hashed.
3. **Execute.** The agent (Claude Code, Codex CLI, Gemini CLI or any ACP agent) runs in a sandbox. Protected files are read-only, network access is closed except to the model, and it holds no push or deploy credentials.
4. **Verify.** Tollgate diffs the result itself and checks it against the rules. It then reruns the base branch's tests in a fresh sandbox the agent never touched.
5. **Approve.** A person approves one candidate hash covering the source, patch, checks and rules, by typing its confirmation code.
6. **Deliver.** Tollgate recomputes the hash. If anything changed, nothing ships; otherwise it opens a draft PR and records signed evidence.

## Repository

| Path | What it is |
| --- | --- |
| [`crates/tollgate-core`](crates/tollgate-core) | Dependency-free trust core: path rules, manifests, scope checks, approval binding, hash-chained journal |
| `src/`, `resources/`, `database/` | Control plane built on [Laravel Rust](https://github.com/laravel/rust) (beta) |
| [`docs/`](docs) | [Plan](docs/PLAN.md), [architecture](docs/ARCHITECTURE.md), [threat model](docs/THREAT-MODEL.md), [decisions](docs/DECISIONS.md) |
| [`site/`](site) | Project website on GitHub Pages |

## Try the trust core

Needs Rust 1.85 or newer and Git 2.40 or newer. The sandbox and verification tests also use Docker, and skip without it:

```sh
cargo test -p tollgate-core
```

The integration test in `crates/tollgate-core/tests/trust_core.rs` shows the two key behaviors:

- An agent's honest fix passes, and the approval breaks if one line changes afterwards.
- A cheating agent that edits a protected test, plants a Git hook and adds a symlink is caught.

## Run the control plane locally

Needs Rust 1.99 or newer, Node 24, Postgres and Docker.

```sh
cp .env.example .env          # set DATABASE_URL, then:
cargo run -- key:generate
cargo run -- migrate && cargo run -- db:seed
npm ci && npm run build
cargo run -- serve
```

The seeder creates an organization, `acme`, with one person per role (`chief@example.com`, `rules@example.com`, `engineer@example.com` and so on; the password is `password`). Its rules have a placeholder check, `make test`: propose a new version with your own check as the chief, and approve it as the rule approver. Then add a repository and start a run:

```sh
cargo run -- tollgate:project acme demo --repo ../my-repo \
  --image 'busybox@sha256:…' --agent-arg sh --agent-arg -c --agent-arg './agent.sh'
cargo run -- tollgate:run 1 --ticket 'Fix the bug' --as engineer@example.com
```

For a repository on GitHub or GitLab, set up the integration on the Integrations page (a GitHub App or a token), then add the project with `--host github --repo owner/name` or `--host gitlab --repo group/project`. Runs on it can start from a ticket on the Runs page, and approved changes arrive as draft pull or merge requests.

Without a queue worker (`cargo run -- queue:work`), set `QUEUE_CONNECTION=sync` to run the whole workflow inside the command. The run then waits for approval in the console. `AGENTS.md` lists the development commands.

## Contributing

Issues and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md); report security issues privately as described in [SECURITY.md](SECURITY.md).

## License

[Apache-2.0](LICENSE). The application skeleton comes from the Laravel Rust starter (MIT); see [NOTICE](NOTICE).
