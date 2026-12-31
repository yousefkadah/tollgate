# What stays the same in 1.x

You can build on what this page names. It works the same in every 1.x release after the one you start with. We add to it, and we don't rename, remove or repurpose anything in it before 2.0. If a security problem ever forces an exception, the changelog says so on top.

## The API

Make a token on the page **Your sign-in**, or with `tollgate:token`. Send it as `Authorization: Bearer tg_…`. A token acts for its person, with what it was allowed when it was made: submit runs, read runs, or both. No token can approve a change, change a rule or read a secret.

| Request | What it does |
| --- | --- |
| `POST /api/runs` | Starts a run. `201` with the run |
| `GET /api/runs/{id}` | The run |
| `GET /api/runs/{id}/evidence` | The signed evidence of a delivered change ([EVIDENCE.md](EVIDENCE.md)). `404` until there is one |
| `GET /api/evidence/key` | The public key the evidence is signed with. Needs no token |
| `GET /api/version` | `{"version": "1.0.0"}` |

To start a run, send JSON:

| Field | |
| --- | --- |
| `project_id` | The project's number. Required |
| `ticket` | The task in words, up to 20,000 characters |
| `ticket_provider`, `ticket_reference` | Instead of `ticket`: `github`, `gitlab`, `jira`, `linear` or `own_system`, and the ticket there |
| `mode` | `analyze`, `assist` or `build`. Required |
| `agent` | Such as `claude-code`, `codex` or `gemini`. Required |
| `base_ref` | The branch to start from. The project's own unless you name one |
| `team` | `true` for several agents on the task |
| `start_at_once` | `true` to start a team without a person reading its plan |
| `tests_first` | `true` to have another agent write the tests first |

A run has `id`, `project_id`, `mode`, `status`, `agent`, `base_commit`, `seal_hash`, `patch_hash`, `report_hash`, `candidate_hash` and `failure`. The last six are `null` until there is something to say. `status` is one of:

`queued` · `running` · `awaiting_plan` · `awaiting_approval` · `approved` · `delivered` · `completed` · `sent_back` · `declined` · `rejected` · `failed` · `blocked` · `stopped`

New fields and new statuses may come. Ignore the ones you don't know.

What is refused has a `message`: `400` for a body that isn't JSON, `401` without a working token, `403` for what the token or its person may not do, `404` for what isn't there or isn't theirs to see, and `422` for something missing or wrong.

## The evidence

Fields of `v1` in [EVIDENCE.md](EVIDENCE.md) are added, never renamed or repurposed. A statement signed today can still be checked with its public key later, with Tollgate or without it.

## The rules

A rule document that works today means the same in every 1.x. A new release never loosens a rule by itself: whatever a new kind of rule allows stays off until your rules say so. The same goes for the files of a policy repository.

## What leaves Tollgate

The records on the Exports page, their hashes, and the `Tollgate-Event`, `Tollgate-Delivery` and `Tollgate-Signature` headers of webhooks.

## Settings and commands

The settings in `.env.example` and the commands these guides name. If one gets a better name, the old one goes on working.

## Updates

You can update from any 1.x to any later one with `tollgate migrate`, and from 1.0.0-beta.4. A backup from any 1.x goes back into the same version or a later one. A database doesn't go back to an earlier version, so make a backup first. Security fixes come out for the latest 1.x.

## What can change

How the pages look and what they are called, the JSON behind them, the database's tables, what workers and the server say to each other (keep them on the same version), `tollgate-core` as a library, and the words of messages.
