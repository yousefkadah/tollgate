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
