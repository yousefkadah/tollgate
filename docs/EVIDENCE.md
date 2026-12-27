# Evidence

Tollgate issues one statement for each delivered change. It is an [in-toto Statement v1](https://github.com/in-toto/attestation/blob/main/spec/v1/statement.md) in a [DSSE envelope](https://github.com/secure-systems-lab/dsse/blob/master/envelope.md), signed with the deployment's Ed25519 key. Tools that take in-toto evidence, JFrog Evidence among them, accept it as it is. No published predicate type for AI agent work fit (December 2026), so the predicate below is Tollgate's own. Decision 0015 explains the choices.

## Getting and checking it

- Download it from the run's page, or `GET /api/runs/{id}/evidence` with a token that may read runs.
- The public key is at `GET /api/evidence/key`: `keyid` is the SHA-256 of the raw public key, in hex.
- `laravel tollgate:verify-evidence [run]` checks each statement's signature, then checks that it says what Tollgate recorded: the patch (down to the delivered patch file's bytes), the seal, the rules, the verification report, the approved candidate, and the journal event it was issued after.
- `laravel tollgate:evidence-key` makes a key. Without one, statements are issued unsigned and the run page says so.

The signature covers DSSE's pre-authentication encoding of `application/vnd.in-toto+json` and the payload bytes, as defined in `crates/tollgate-core/src/evidence.rs`.

## v1

`predicateType`: `https://github.com/yousefkadah/tollgate/blob/main/docs/EVIDENCE.md#v1`

`subject`:

- `run-{id}.patch` with `sha256`: the approved patch, by the SHA-256 of its bytes. The same bytes Tollgate published.
- On a code host, the draft's URL with `gitCommit`: the commit Tollgate created.

`predicate`:

| Field | What it holds |
| --- | --- |
| `run` | `id`, `url`, `mode`, `requestedBy` (`id`, `name`), `startedAt` |
| `task` | `sha256` of the ticket text the agent read; `source` (`provider`, `reference`, `url`, `digest`) when it came from a tracker |
| `agent` | `name`, the sandbox `image` (pinned by digest) and the `command` it ran, as the journal recorded it: for a CLI agent, the CLI's whole command line |
| `model` | `route`, `provider`, `model`, `spentCents` and `ownPlanTokens`, or `null` when the run had no route. `ownPlanTokens` is the tokens the run used of its requester's own ChatGPT plan, or `null` when the organization paid |
| `rules` | `fingerprint` of the rules in force and the rule `versions` |
| `seal` | `repository`, base `commit` and the sealed `tree` hash. `submodules` lists the paths that link to other repositories, which the sealed tree leaves out; it is there only if the commit has any |
| `verification` | `report` hash, `sandbox`, `isolated`, and each check's `name` and `passed` |
| `candidate` | The candidate hash the human approved |
| `approval` | `by` (`id`, `name`) and `at` |
| `approvals` | Everyone whose approval counted: `by` (`id`, `name`), `at`, and the `role` they had in the organization when it was counted for the delivery, such as `chief_engineer`. Statements from 1.3.0 and earlier have no `role` |
| `review` | The risk `score` and its `model`, each of the `requirements`, the `reviewers` with their findings, and `security`: the `topics` the change was about, whether the check `counts` for approvals, its hash (`check`), the points left `open` and, if it gave no answer, why (`no_check`). `security` is `null` for a change about none of the lists |
| `proof` | For a bug fix, what came of steps that show the bug, run on the old code and with the change: `by`, the `verdict` (`gone`, `still_there`, `unclear`, or `not_shown` if the bug didn't show on the old code), the hash of the whole `proof` as in the journal, what the steps say it `shows` and what is `not_checked`. If there are no steps, these are `null` and `no_proof` says why. `another_said` has the verdict of another proof that says the opposite. No approval needed it. `null` if nobody asked for one. Statements from 1.3.0 and earlier have no `proof` |
| `delivery` | Where the change went: `provider`, `branch`, `commit`, `url`, `number`, or `null` for a local project |
| `journal` | The hash of the run's journal event the statement was issued after. The next event, `evidence.issued`, records the statement's SHA-256, so the journal and the statement point at each other |

Fields are added, never renamed or repurposed, within v1.
