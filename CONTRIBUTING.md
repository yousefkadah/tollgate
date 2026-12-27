# Contributing to Tollgate

Thanks for helping. [docs/PLAN.md](docs/PLAN.md) lists what is still open. Trying a code host, a tracker or a model provider that nobody has used for real yet, and telling us how it went, helps as much as code.

## Before you start

- For anything bigger than a small fix, open an issue first so we can agree on the approach.
- Read [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). If your change touches agent output, credentials, approvals or rules, read [docs/THREAT-MODEL.md](docs/THREAT-MODEL.md) too.
- Security issues go through [SECURITY.md](SECURITY.md), not public issues.

## Where things are

| Path | What it is |
| --- | --- |
| [`crates/tollgate-core`](crates/tollgate-core) | The trust core, with no dependencies: path rules, manifests, scope checks, approval binding, the hash-chained journal |
| `src/`, `resources/`, `database/` | The control plane, built on [Laravel Rust](https://github.com/laravel/rust) with Inertia and React |
| [`images/`](images) | A pinned image for each agent's CLI |
| [`docs/`](docs) | The guides, the design and every decision |
| [`site/`](site) | The website. The road on it is built from `resources/js/site/` with `npm run build:site` |

## Run it from the source

You need Rust 1.99 or newer, Node 24 and Docker. `.env.example` uses SQLite; set `DATABASE_URL` to use Postgres, as production should.

```sh
cp .env.example .env
cargo run -- key:generate
cargo run -- migrate && cargo run -- db:seed
npm ci && npm run build
cargo run -- serve
```

The seeder creates an organization, `acme`, with one person per role: `chief@example.com`, `rules@example.com`, `engineer@example.com` and so on, with the password `password`. Its rules have a placeholder check, `make test`. Propose a new version with your own check as the chief, and approve it as the rule approver. Then add a project and start a run:

```sh
cargo run -- tollgate:project acme demo --repo ../my-repo \
  --image 'busybox@sha256:…' --agent-arg sh --agent-arg -c --agent-arg './agent.sh'
cargo run -- tollgate:run 1 --ticket 'Fix the bug' --as engineer@example.com
```

To use it like a release instead, build it with `npm ci && npm run build && cargo build --release`. Then follow the [quickstart](README.md#quickstart) in the checkout's folder, with `target/release/tollgate` in place of `./tollgate`.

## Try the trust core alone

It needs Rust 1.85 or newer and Git 2.40 or newer, and no database. The sandbox tests also use Docker, and skip without it:

```sh
cargo test -p tollgate-core
```

`crates/tollgate-core/tests/trust_core.rs` shows the two things it is for: an honest fix passes, and its approval breaks if one line changes afterwards. An agent that edits a protected test, plants a Git hook and adds a symlink is caught.

## Ground rules

- `crates/tollgate-core` takes no new dependencies. If a test needs a dev-dependency, explain why in `docs/DECISIONS.md`.
- Never loosen a guardrail to make a test pass.
- Every pull request needs tests, plus these checks passing:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm run check
npm test
```

## Sign your commits (DCO)

Tollgate uses the [Developer Certificate of Origin](https://developercertificate.org/). Add a sign-off line to every commit:

```sh
git commit -s -m "Describe the change"
```

This certifies that you wrote the change or have the right to submit it under the project's license.

## AI-assisted contributions

AI-assisted pull requests are welcome. You are responsible for every line: say in the PR description which tools you used and how you checked the result.
