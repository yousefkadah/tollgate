# Tollgate

**AI agents write the code. You approve the exact change.**

Tollgate is an open-source control plane for AI coding agents: the gate between them and your code. You set one set of rules for every agent and every project. Tollgate runs each agent in a sandbox under those rules, checks its work itself, and delivers only the exact change a person approved. It runs on your own computer, or on a server of yours for a whole team.

**[Website](https://yousefkadah.github.io/tollgate/)** | **[See how it works](https://yousefkadah.github.io/tollgate/#network)** | **[Quickstart](#quickstart)** | **[Guide](docs/GUIDE.md)** | **[What's new in 1.3](CHANGELOG.md)**

![The live road on Tollgate's dashboard: garages for the projects, sandboxes where agents work, an arch for the rules, a hall for the checks, and your gate before the bridge to GitHub. Each truck is a run. Two wait at the gate, and a list beside the road opens them.](site/live-road.jpg)

*The dashboard, here with made-up projects. Every truck is a run, and nothing passes the gate without a person's yes.*

## Why

AI agents made writing code faster and trusting it slower. Reviews pile up, nobody can tell which change needs a close look, and agents have been caught editing tests to make them pass.

| Without a gate | With Tollgate |
| --- | --- |
| An agent can touch any file | It can change only what your rules open. Tests, migrations and settings can stay locked |
| "All tests pass," says the agent | Tollgate runs your checks itself, in a fresh sandbox the agent never saw |
| Someone adds a commit after your review | Your yes is for one exact change. If a character differs, nothing ships |
| Every tool has settings of its own | One set of rules for Claude Code, Codex, Gemini and the rest |
| Nobody knows later who allowed what | Signed evidence for each change, and a journal in which a later edit shows |

## What you get

**Before an agent starts**

- **Rules in plain words.** Which files agents may change, which checks must pass, who approves, which models may see which code, and what it may cost. Teams can make them stricter, never looser.
- **Security lists, ready to use,** for logins, admin pages, payments, newsletters and more. The agent gets the one its task needs, and another agent checks the change against it.
- **A plan for a big task.** One agent splits it, you start the plan, and several work at the same time, each on its own files.

**While it works**

- **A closed sandbox.** The agent reaches its model and nothing else. It holds no key to push or deploy with.
- **A live road.** You see where every agent is, how long it usually takes, and what waits for you.
- **A road for each task.** Everyone who works on it has a place there. Press one to see what it got and what it never sees. *In the next release.*
- **Tests by another agent.** One writes the tests from your task. The one that writes the code can't touch them.

**Before you say yes**

- **The change, easy to read:** file by file, with the words that changed marked, and explained by an agent if you like.
- **A risk score with its reasons.** When it is high, your rules can ask for more people, or for a chief engineer.
- **The bug before the fix, and gone with it.** Another agent that never sees the fix writes steps that show the bug, and Tollgate runs them on the old code and the new. *In the next release.*

**After your yes**

- **All the way to the merge.** A pull request on your code host. For a project in a folder, the page goes along until the change is merged and gives you the command that comes next.
- **A look back.** Two weeks after the merge, Tollgate checks what became of the change, and keeps a scorecard for each agent.

**And when you want more:** tickets your team marked [start by themselves](docs/GUIDE.md#autopilot), an AI [answers on every page](docs/GUIDE.md#ask-ai-on-any-page), agents [pass on what they learned](docs/GUIDE.md#let-agents-learn-from-each-other), and errors in production [become proposals](docs/GUIDE.md#proposals-from-production). A person still approves every change.

## How a change gets through

[![The road of one task. A lead, a test writer and two coders each have a yard beside it. Trucks carry their work under the arch of your rules and through the hall of your checks to two agents who read it, and then to your gate, which stands before the bridge to GitHub.](site/task-road.jpg)](https://yousefkadah.github.io/tollgate/#network)

*One task and everyone who works on it. [Play it yourself](https://yousefkadah.github.io/tollgate/#network) on the website: see what each one gets and never sees, and what happens when an agent edits a test, the fix is wrong, or a line changes after your yes.*

1. **Rules.** They come from the organization, the team and the project. A lower level can only tighten them.
2. **Seal.** The exact source the agent starts from is recorded and hashed.
3. **Execute.** Claude Code, Codex, Gemini or any other agent works in a sandbox, with protected files read-only.
4. **Verify.** Tollgate compares the result with the source itself, holds it to the rules and runs your checks.
5. **Approve.** You read the change and type the code of one hash. It covers the source, the change, the checks and the rules. Or you send it back with notes, or decline it.
6. **Deliver.** Tollgate works the hash out again. If anything changed, nothing ships. Otherwise the pull request opens, with signed evidence.

## Quickstart

See the gate stop an agent in about ten minutes, with one program and one file as the database. You need a Mac or Linux, Git, and Docker running. Tollgate doesn't run on Windows.

Download [the latest release](https://github.com/yousefkadah/tollgate/releases/latest) for your computer. With the [GitHub CLI](https://cli.github.com) 2.49 or newer, signed in with `gh auth login`, on a Mac with an Apple chip:

```sh
gh release download v1.3.0 --repo yousefkadah/tollgate --pattern '*aarch64-apple-darwin*'
gh attestation verify tollgate-v1.3.0-aarch64-apple-darwin.tar.gz --repo yousefkadah/tollgate
tar -xzf tollgate-v1.3.0-aarch64-apple-darwin.tar.gz
cd tollgate-v1.3.0-aarch64-apple-darwin
```

The second command checks that this repository's release workflow built the file ([SECURITY.md](SECURITY.md#verifying-a-release)). Then, in that folder, as an ordinary user who may use Docker:

```sh
cp .env.example .env
./tollgate key:generate
./tollgate migrate
./tollgate tollgate:quickstart
./tollgate serve
```

The quickstart makes a small repository whose `src/total.sh` subtracts instead of adding, a test that catches it, and rules that protect the tests. Two agents get the same ticket:

- One tries to pass by rewriting the test. The test is read-only in its sandbox, so it still fails, and the run stops before anyone is asked to read it.
- One fixes the code. The check passes, and the change waits for a person.

Open http://localhost:8000, sign in as `chief@example.com` with the password `password`, and approve the change with the code the quickstart printed.

<details>
<summary>On Linux, on an Intel Mac, or if something goes wrong</summary>

- **On Linux,** put `x86_64-unknown-linux-gnu` or `aarch64-unknown-linux-gnu` in place of `aarch64-apple-darwin`. Get the GitHub CLI from its own site: the one some distributions ship is too old for the second command.
- **On an Intel Mac,** which nobody has tried yet, or for unreleased changes, [build it from the source](CONTRIBUTING.md#run-it-from-the-source).
- **If a Mac refuses to open the program,** you downloaded it in a browser. It isn't signed with an Apple certificate, so use the commands above.
- **If it says Docker isn't running,** start Docker and run it again.
- **In production** the quickstart refuses to run, since it creates people with a known password.

</details>

## Use it alone, on your own projects

If you look after your projects by yourself, you hold every role: you set the rules, start the runs and approve the changes. Download the release as in the [quickstart](#quickstart), and in its folder run:

```sh
cp .env.example .env
./tollgate key:generate
./tollgate migrate
./tollgate tollgate:setup
./tollgate serve
```

If you ran the quickstart there, skip the first two and set `DATABASE_URL` in `.env` to a new file, such as `sqlite://storage/app/mine.sqlite?mode=rwc`, since the demo has people of its own.

1. **Your account.** Open the link `tollgate:setup` printed. It works for an hour. The form makes your account, your organization and your first rules.
2. **Your projects.** Press **Add the skills** on the Projects page, then type `/add-to-tollgate` in your own Claude Code. It prepares them all: the checks, the paths no agent may touch and the image. Or name a folder yourself, or connect GitHub, GitLab, Bitbucket or Azure DevOps.
3. **Your first run.** Describe a task. Your own Claude Code does it, on the Claude plan you have, with no API key.

The [guide](docs/GUIDE.md) goes on from here.

## Run it for a team

One Tollgate on a server of yours, which everyone opens in the browser:

```sh
docker run --rm ghcr.io/yousefkadah/tollgate/server:<version> tollgate:server-settings tollgate.example.com > .env
docker compose up --detach
docker compose run --rm server tollgate:setup
```

The Compose file is in every release, as `deploy/compose.yaml`. It brings Postgres, a certificate for your domain and a backup every day. Agents and checks run on machines you choose. For a few people, one Linux machine does it all. [docs/SERVER.md](docs/SERVER.md) has the steps.

- **People.** Invite them in the browser, give each a role, and choose who sees which project. Someone who gets a say in approvals or rules needs a second person's OK.
- **Signing in.** Single sign-on with your identity provider, or a password with a second step.
- **Who did what.** One page tells it in plain words. The full record can go to Splunk, Datadog, Elasticsearch or a storage bucket.

## Works with

| | |
| --- | --- |
| **Agents** | Claude Code, Codex CLI, Gemini CLI, any Agent Client Protocol agent, or a command of your own |
| **Your own plan** | Claude, through your own Claude Code. ChatGPT, with Codex |
| **Code** | GitHub, GitLab, Bitbucket Cloud, Azure DevOps, or a folder on your computer |
| **Tickets** | GitHub, GitLab, Jira, Linear |
| **Production** | Sentry, PagerDuty, Datadog |
| **Sandboxes** | Docker, gVisor, Kata Containers, E2B, on your own machines or on workers |
| **Messages** | Email, Slack, Microsoft Teams, signed webhooks |

## Good to know

- **It is stable.** What you build on Tollgate, such as its API, the evidence and your rules, works the same in every 1.x. [docs/STABLE.md](docs/STABLE.md) says what exactly.
- **It is yours.** It runs on your computer or your server, and your code goes to the model your rules allow, to your code host, and to E2B if you choose it. Nothing is sent to us, with one exception from the next release on: if you connect Bitbucket or Slack with one press, that sign-in goes through [a small server of ours](https://github.com/yousefkadah/tollgate/tree/main/sign-in-server). It keeps nothing and never sees your code, and you can do without it.
- **What has met the real world.** Changes have gone from a task to the merge on GitHub, with Claude Code on a Claude plan. Linear, Bitbucket and Slack have been connected with real accounts, but no change has gone to Bitbucket yet. The other code hosts, trackers and model providers, and E2B, are tested against stand-ins, and nobody has tried Kata Containers yet. If you try one, [tell us how it went](https://github.com/yousefkadah/tollgate/issues).
- **What is still to come.** Nobody outside the project has reviewed the [threat model](docs/THREAT-MODEL.md) yet. It lists what Tollgate protects against, and what it doesn't.

## Documentation

| | |
| --- | --- |
| [Guide](docs/GUIDE.md) | Everything you can do with it, from your first project to Autopilot |
| [On a server](docs/SERVER.md) | Set it up for a team, back it up, update it |
| [What stays the same](docs/STABLE.md) | The API, the evidence and the rules in every 1.x |
| [Evidence](docs/EVIDENCE.md) | What is signed for each change, and how to check it |
| [Architecture](docs/ARCHITECTURE.md), [threat model](docs/THREAT-MODEL.md) and [decisions](docs/DECISIONS.md) | How it is built, what it guards against, and why |
| [Plan](docs/PLAN.md) and [changelog](CHANGELOG.md) | What is left, and what is new |

## Contributing

Issues and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) says how to run it from the source. Please report security issues privately, as described in [SECURITY.md](SECURITY.md).

## License

[Apache-2.0](LICENSE). The application skeleton comes from the Laravel Rust starter (MIT); see [NOTICE](NOTICE).
