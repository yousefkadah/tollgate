# Tollgate

Tollgate is an open-source control plane for AI coding agents. A chief engineer sets one set of rules; Tollgate runs each agent in a sandbox under those rules, verifies the result independently, and delivers only the exact diff a human approved.

## Start here

1. Read `docs/PLAN.md` and work on the first unchecked milestone. Write its acceptance tests first.
2. Read `docs/ARCHITECTURE.md` for the design and `docs/THREAT-MODEL.md` before touching anything that handles agent output, credentials, approvals or rules.
3. Record any decision that changes the design in `docs/DECISIONS.md`.

## Repository layout

- `crates/tollgate-core/` is the trust core: scope rules, path patterns, manifests and diffs, scope checks, candidate and approval binding, the hash-chained journal. It has no third-party dependencies.
- Everything else is the Laravel Rust control plane (see the app guide below).
- `images/` holds the pinned agent images, one per CLI; `tests/agent_images.rs` runs each real CLI through the gateway.
- `docs/` holds the guides (`GUIDE.md`, `SERVER.md`), the plan, architecture, threat model and decisions.
- `site/` is the GitHub Pages site, deployed by `.github/workflows/pages.yml`. The road on it is the app's own: `npm run build:site` builds `site/road.js` from `resources/js/site/`, and the file isn't committed.

## Commands

- Trust core only: `cargo test -p tollgate-core` (fast, works without a database)
- Everything: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`
- Frontend: `npm run check`, `npm run types:check` and `npm test`
- Fuzz the core (nightly and `cargo install cargo-fuzz`): `cd crates/tollgate-core && cargo fuzz run pattern` (also `normalize_path`, `manifest_scan`, `bundle`, `tar`)

## Rules for agents working in this repo

- Do not add dependencies to `crates/tollgate-core`. Dev-dependencies for tests need a note in `docs/DECISIONS.md`.
- Every trust decision is made in the core and called from the app, never re-implemented in the app.
- Never weaken a guardrail, protected path, scope check or approval check to make a test pass. Stop and ask instead.
- API tokens must never approve changes, edit rules or read integration secrets. Those need a browser session and a human role.
- Worker tokens work only on the worker routes. Never take a worker's word for a change or a report: rebuild changes on the control plane's own seal and check reports against the run's required checks.
- Never log secrets, tokens or model keys. Integration tokens are stored as `Encrypted<String>`.
- Do not name the run model `Run`; it is `AgentRun`, because `Run` belongs to the workflow API.
- Keep `cargo clippy -- -D warnings` clean and public items documented in the core (`missing_docs`).
- Sign off commits (`git commit -s`) as described in `CONTRIBUTING.md`.

## Laravel Rust app guide

The control plane is a full-stack Laravel for Rust application with an Inertia + React + TypeScript + Tailwind frontend. The guidance below comes from the Laravel Rust starter and applies to everything outside `crates/`.

### Project layout

- `src/app.rs` — Application configuration (`Application::configure()`), migrations, auth, routing, and middleware.
- `src/routes/` — Route definitions (`web.rs`, `api.rs`, `channels.rs`).
- `src/http/handlers/` — Request handlers organized by resource.
- `src/http/middleware/` — Application middleware (including `HandleInertiaRequests`).
- `src/models/` — Database models and factories.
- `src/config/` — Application configuration structs.
- `src/console/` — Console commands.
- `src/events/` & `src/listeners/` — Application events and listeners.
- `database/migrations/` — Database migrations.
- `resources/js/pages/` — Inertia React page components.
- `tests/` — Feature and direct component tests (`#[laravel::test]`).

### Commands

- Run tests: `cargo test` (filter by name, e.g. `cargo test posts`)
- Run app commands: `laravel <command>` (e.g. `laravel route:list`, `laravel list`, `laravel migrate`), or `cargo run -- <command>` if the `laravel` CLI is not installed
- Lint Rust: `cargo clippy --all-targets`
- Format Rust: `cargo fmt`
- Typecheck frontend: `npm run types:check`
- Lint/format frontend: `npm run check` / `npm run check:fix`
- Build frontend assets: `npm run build` (or `npm run build:ssr` for SSR)

### Conventions

- Check the installed framework docs first. Never guess Laravel for Rust APIs from Laravel PHP or other Rust frameworks—use the `writing-laravel-rust-apps` skill to locate and read the exact Markdown docs for the installed `laravel-rust` version.
- Check sibling files before adding new code and match the application's existing patterns. Be disciplined about creating new folders—organize cleanly by domain, keep a model's factory and policy in the same file as the model, and group small sets of events or listeners together rather than splitting every type into its own file.
- Keep handlers lean and resource-oriented, using standard CRUD actions (`index`, `show`, `create`, `store`, `edit`, `update`, `destroy`). When an operation doesn't fit those verbs, create a focused sub-resource handler module rather than adding custom verb functions to an existing resource.
- Write expressive, direct, idiomatic Rust. Favor clear domain names, short cohesive functions, and shallow structure over layers of indirection (no speculative repositories or abstract wrappers). Use comments sparingly—only for a non-obvious *why*, never to narrate what the code does.
- Keep tests straightforward and focused on app behavior. Write HTTP feature tests (`app.get`, `app.post`, etc.) with subsystem fakes (`queue::fake`, `mail::fake`, etc.), and test jobs, listeners, and scheduled logic directly in their own test files. Verify changes with real tests rather than throwaway scripts, and do not test framework behavior itself.

### Skills

Load the relevant skill under `.agents/skills/` when working on these areas:

- `writing-laravel-rust-apps` — Locating version-matched framework docs, application structure, resource handlers, action functions, and Rust style.
- `database-and-models` — Models, typed queries, relationships, forward-only migrations, schema builder, and factories.
- `validation-and-input` — Typed request bodies (`Valid<T>`), query structs (`Query<T>`), authorization hooks, and custom rules.
- `auth-and-authorization` — Session/request authentication, auth pages, `#[policy]` structs, and permission checks.
- `queues-and-workflows` — Queued jobs, durable workflows, events, listeners, and scheduled tasks.
- `testing-laravel-rust-apps` — Writing feature tests, database/factory/seeder setup, faking subsystems, and testing jobs and scheduled code directly.
- `inertia-frontend` — Building Inertia v3 + React + TypeScript pages, forms, shared props, and Vite Plus assets.
- `upgrading-laravel-rust` — Upgrading `laravel-rust` to the latest release and applying applicable changes from the bundled `docs/upgrade.md`.
