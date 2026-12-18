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

## 0008 Exact patches and fail-closed verification

**Decided:** December 2026.

- **The patch comes from manifests.** Tollgate copies the seal into a throwaway repository, overlays exactly the changes the scope check passed, and runs `git diff --binary`. It refuses if the work tree changed after inspection, or if any change is a symlink or touches `.git` in any letter case.
- **The throwaway repository ignores the code's own Git settings.** Its git directory sits outside the tree. It has no system or global config, no hooks, and no excludes. Attributes are read from the empty tree (`--attr-source`, which needs Git 2.40+), so a repository's `.gitattributes` can't convert line endings or mark text as binary. `git add --force` keeps files `.gitignore` would hide. Applying a patch happens outside any repository.
- **A patch carries the tree hash it must produce.** Applying it anywhere fails unless the result has exactly that hash.
- **Verification fails closed.** It refuses to run with no required checks. Each check runs in a new sandbox with no network on a fresh copy of the seal with the patch applied. A candidate can be built only from a report that passed, ran in an isolated sandbox, and covers the exact seal, patch and resulting tree. The local driver can't produce an approvable change.
- **Checks combine like scope rules.** Lower levels can add checks but not remove them. Two levels that give the same check name different commands are refused rather than resolved. The candidate's rule fingerprint covers both scope rules and checks.
