# Contributing to Tollgate

Thanks for helping. Tollgate is early, so the most useful contributions follow [docs/PLAN.md](docs/PLAN.md).

## Before you start

- For anything bigger than a small fix, open an issue first so we can agree on the approach.
- Read [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). If your change touches agent output, credentials, approvals or rules, read [docs/THREAT-MODEL.md](docs/THREAT-MODEL.md) too.
- Security issues go through [SECURITY.md](SECURITY.md), not public issues.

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
