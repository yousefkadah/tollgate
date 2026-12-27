# Tollgate

**Let AI agents write code under your rules, and prove every change before it merges.**

Tollgate is an open-source control plane for AI coding agents. A chief engineer sets one set of rules for every agent and repository. Tollgate then runs each agent in a sandbox under those rules, verifies its work independently, and delivers only the exact diff a human approved.

> **Status: 1.3.** [v1.3.0](https://github.com/yousefkadah/tollgate/releases/tag/v1.3.0) is the latest stable release: [docs/STABLE.md](docs/STABLE.md) says what stays the same in every 1.x. Nobody outside the project has reviewed its threat model yet, so start with a project where a mistake is easy to undo.

What it does today:

- **The gate.** Agents run in a sandbox under your rules: Claude Code, Codex CLI, Gemini CLI or any Agent Client Protocol agent. Tollgate checks the result itself, and people approve the exact change, decline it or send it back.
- **For one developer.** Set it up from a link, have your own Claude Code prepare your projects, or add one from a folder or a repository yourself, run Claude Code on your own plan, and see on a live road where every agent is, what waits for you and what to do next. On every page you can ask an AI, such as your own Claude Code, which answers and fills in the forms for you to check.
- **Several projects, clearly apart.** One switcher narrows every page to a project, shows which ones need you, and each project has its own mark and its own dashboard.
- **A team of agents on one task.** One agent plans, you start the plan, several work at once on their own parts, and you approve one change.
- **Agents that learn your project.** What one agent finds out the hard way, the next one starts with, once you approved its change and kept the lesson.
- **Ready security lists.** What keeps a login, a super admin, a newsletter and more safe. The agent gets the list its task needs, another agent holds the change against it, and you tick what is still open before you approve. Projects you already have get a check-up.
- **For a team of people.** Invite people in the browser and choose who sees which project. Roles, a second step at sign-in, single sign-on, rules that ask for more approvals as risk rises, AI reviewers, budgets and model routes, notifications, rules from a Git repository, and one page that says who did what.
- **On a server of your own.** One Compose file with `https`, a database and a backup every day, and agents on machines you choose.
- **Where it works.** GitHub, GitLab, Bitbucket and Azure DevOps for code, and tickets from GitHub, GitLab, Jira and Linear. Runs can go to your own workers, gVisor or E2B.
- **Proof.** Signed evidence for each delivered change, a hash-chained journal you can export, audits of what became of each merged change, and scorecards for each agent.
- **Autopilot.** Where your rules say so, tickets your team labelled start by themselves, a change whose checks failed goes back to its agent, told what failed, and so does one whose pull request got a failed check or a comment from your team. A person still approves every change.
- **Follow-up from production.** Proposals from Sentry, PagerDuty and Datadog for a test, an alert or a runbook, each started by a person.

Tried for real, and not yet: a run has gone from an issue on GitHub, through Claude Code on a Claude plan, to a draft pull request there, and a comment on that pull request led to a second attempt on it. Codex on a ChatGPT plan and the setup helper's chat haven't met the real services yet, and the other integrations and model providers are tested against faked ones. An outside review of the threat model and a tested disclosure process are still to come. [CHANGELOG.md](CHANGELOG.md) says what is new, and [docs/PLAN.md](docs/PLAN.md) what is left.

![The live road on Tollgate's dashboard: garages for the projects, sandboxes where agents work, an arch for the rules, a hall for the checks, and your gate before the bridge to GitHub. Each truck is a run. Two wait at the gate, and a list beside the road opens them.](site/live-road.jpg)

*The live road on the dashboard, here with made-up projects. Every truck is a run, and nothing passes the gate without a person's yes.*

## Why

AI agents made writing code faster but trusting it slower. Review queues grow, reviewers can't tell which changes need scrutiny, and agents have been caught editing tests to make them pass. The platforms that run agents govern them only inside their own product.

Tollgate is a neutral layer that works across code hosts and agents, and you run it on your own servers.

## How it works

1. **Rules.** Org, team and repo rules set writable and protected paths, allowed agents and models, budgets and required checks. Lower levels can only tighten.
2. **Seal.** The exact source the agent starts from is recorded and hashed.
3. **Execute.** The agent (Claude Code, Codex CLI, Gemini CLI or any ACP agent) runs in a sandbox. Protected files are read-only, network access is closed except to the model, and it holds no push or deploy credentials.
   For a big task, a team can do this step: a lead agent plans who does what, you start the plan, and each agent may change only its part. Tollgate joins the parts into one change, and everything below happens to that change once (0088).
4. **Verify.** Tollgate diffs the result itself and checks it against the rules. It then reruns the base branch's tests in a fresh sandbox the agent never touched, beside any database or cache the rules say the tests need.
5. **Approve.** The run's page shows the change file by file, with the words that changed marked. An agent can explain it above the files, as a simple flow and a performance flow; the guide counts for nothing in the approval (0072). People approve one candidate hash covering the source, patch, checks and rules, by typing its confirmation code. Rules can ask for more than one person, or a chief engineer, for some paths or for a change the trust core scores as risky; every point of the score comes with its reason. Anyone who may approve can instead decline the change, saying why, or send it back to the agent with notes. The next attempt starts from the same source with the notes in its task. It is checked and verified again, and needs its own approvals, up to the rules' attempt cap (three unless they say otherwise). The page names the people whose approval still counts, and Tollgate tells them as soon as the change waits, by email, Slack or Teams.
6. **Deliver.** Tollgate recomputes the hash. If anything changed, nothing ships; otherwise it opens a pull request, ready or as a draft, and records signed evidence. The run's page then shows every check your other systems run there, such as CI, Snyk or SonarQube, and Tollgate's own check can wait for the ones your rules name (0073).

## Repository

| Path | What it is |
| --- | --- |
| [`crates/tollgate-core`](crates/tollgate-core) | Dependency-free trust core: path rules, manifests, scope checks, approval binding, hash-chained journal |
| `src/`, `resources/`, `database/` | Control plane built on [Laravel Rust](https://github.com/laravel/rust) (beta) |
| [`docs/`](docs) | [Plan](docs/PLAN.md), [architecture](docs/ARCHITECTURE.md), [threat model](docs/THREAT-MODEL.md), [decisions](docs/DECISIONS.md) |
| [`site/`](site) | Project website on GitHub Pages |

## Quickstart

See the gate stop an agent in about ten minutes, with one binary and a SQLite file. Needs a Mac or Linux, Git, and Docker installed and running. Tollgate doesn't run on Windows.

Download [the latest release](https://github.com/yousefkadah/tollgate/releases/latest) for your computer. With the [GitHub CLI](https://cli.github.com) 2.49 or newer, signed in with `gh auth login`, on a Mac with an Apple chip:

```sh
gh release download v1.3.0 --repo yousefkadah/tollgate --pattern '*aarch64-apple-darwin*'
gh attestation verify tollgate-v1.3.0-aarch64-apple-darwin.tar.gz --repo yousefkadah/tollgate
tar -xzf tollgate-v1.3.0-aarch64-apple-darwin.tar.gz
cd tollgate-v1.3.0-aarch64-apple-darwin
```

On Linux, put `x86_64-unknown-linux-gnu` or `aarch64-unknown-linux-gnu` in place of `aarch64-apple-darwin`, and get the GitHub CLI from its own site: the one some distributions ship is too old for the second command. That command checks that this repository's release workflow built the file ([SECURITY.md](SECURITY.md#verifying-a-release)). A Mac may refuse to open the program if you download it in a browser instead, because it isn't signed with an Apple certificate.

Then, in that folder, as an ordinary user who may use Docker, not as root:

```sh
cp .env.example .env
./tollgate key:generate
./tollgate migrate
./tollgate tollgate:quickstart
./tollgate serve
```

If it says Docker isn't running, start Docker and run it again.

Releases are built for Linux (x86-64 and Arm) and macOS (Arm). On an Intel Mac, which nobody has tried yet, or to try unreleased changes, build from a checkout with Rust 1.99 or newer and Node 24: `npm ci && npm run build && cargo build --release`. Then run the same commands from the checkout's folder, with `target/release/tollgate` in place of `./tollgate`.

The quickstart makes a small repository whose `src/total.sh` subtracts instead of adding, a test that catches it, and rules that protect `tests/**`. Two agents get the same ticket:

- One tries to make the test pass by rewriting it. `tests/` is read-only in its sandbox, so the test still fails and the run stops before anyone is asked to review it.
- One fixes the code. The check passes, and the change waits for a person.

Open http://localhost:8000, sign in as `chief@example.com` with the password `password`, and approve the change with the code the quickstart printed. The quickstart refuses to run in production, since it creates people with a known password.

## Use it alone, on your own projects

If you look after your projects by yourself, you hold every role: you set the rules, start the runs and approve the changes. Download and unpack the release as in the [quickstart](#quickstart), and in its folder run the commands below. If you ran the quickstart there, skip the first two and set `DATABASE_URL` in `.env` to a new file, such as `sqlite://storage/app/mine.sqlite?mode=rwc`, since the demo has people of its own.

```sh
cp .env.example .env
./tollgate key:generate
./tollgate migrate
./tollgate tollgate:setup
./tollgate serve
```

1. **Your account.** Open the link `tollgate:setup` printed. It works for an hour, and only until someone has an account. The form makes your account, your organization and the rules to start from.
2. **Your project.** Name a folder on your computer. Tollgate reads what is committed and suggests the command every change must pass, the paths no agent may change, such as your tests, and a Docker image, which it pins by digest. For a repository on GitHub, press **Connect GitHub** on the Integrations page first, then pick it from the list, and Tollgate reads it the same way. GitLab, Azure DevOps and Bitbucket are connected there too, and their repositories are listed and read the same way.
   The dashboard shows how far you are and has one button for the next step, until you approve your first change.
   With several projects, or when you aren't sure what to fill in, let your own Claude Code do it: see [below](#let-your-claude-code-prepare-your-projects).
3. **Your first run.** Describe a task. "Claude Code on your computer" is chosen for you: you run your own Claude Code, on your own Claude plan. The other agents need a model route, and an image with their CLI.

When you approve a change to a project in a folder, the run's page goes along until it is merged. It looks in the folder, ticks off what you did and gives you one command, `tollgate:take-home`. That one goes all the way with you: onto a new branch, committed, pushed, on to the pull request, and after the merge back to your main branch. It shows each Git command and asks before it runs it (0111). For a project on a code host, it arrives as a pull or merge request: ready for review if you work alone, a draft in a team, or as your rules say.

**Checks run without internet,** so the image must already have the packages your tests need. The page gives you a command that builds one. For a Node project it looks like this:

```sh
docker build -t my-app-checks -f - ~/code/my-app <<'EOF'
FROM node:24-bookworm-slim
WORKDIR /
COPY package*.json ./
RUN npm ci
EOF
```

Then name `my-app-checks` as the image. Tollgate copies your source to `/work`, and Node finds the packages in the folder above it.

### Let your Claude Code prepare your projects

On the **Projects** page, press **Add the skills**. Then open Claude Code in the folder that holds your projects, one or many, and type:

```text
/add-to-tollgate
```

It reads each project and its CI: which branch changes go to, which checks are quick and catch mistakes, which packages and services those need, what a merge sets off, and which project to start with. It changes nothing in your projects, never opens secrets, and asks you at most three questions. Then Tollgate builds the images and tries the checks in its sandbox, so you learn now, and not on the first run, whether they work. It also breaks every file an agent may change and runs the checks again: if none of them notices, the project can't be added yet.

Each project then waits on the Projects page with everything it would get: the commands, the paths, the image and what to watch out for. Press **See what would happen** to watch, on a small map, what Tollgate would do with a good change, a broken one or one to a protected file. Under **Ask your Claude Code** are ready words to have it fix a failing check, explain the project or change something. When it is right, press **Add this project**. Nothing is added before that. If your clone comes from GitHub, GitLab, Bitbucket or Azure DevOps and you connected it, approved changes arrive there as pull or merge requests; otherwise they stay on your computer ([DECISIONS.md](docs/DECISIONS.md), 0085).

A project may link to other repositories, as submodules or because a work tree was committed by accident. Those links stay out of the agent's copy and as they are in every change, and the project's card names them. A check that needs a submodule's files can't pass yet (0087).

This is for someone who works alone, on the computer Tollgate runs on. A team's projects are added with `tollgate:project`.

### Give a big task to a team

One agent is best for a small task. For a big one that splits well, such as an API, its page and its docs, choose **A team** when you start a run.

1. **The lead plans.** One agent reads the code and splits the task into parts. Each part has a task and the only files its agent may change. It can change nothing itself.
2. **You start the plan.** The run waits, and its page shows who would do what. Press **See how it will go** to watch it on the picture first. Change a part, take one out, add one, or let one agent do it all. Starting the plan approves no code. If you'd rather not be asked, choose **Start at once**.
3. **The agents work,** at the same time where the plan lets them, each in its own sealed copy with every other file locked. Agents of a later step see what the earlier ones made and what they said.
4. **You approve one change.** Tollgate joins the parts itself, holds the whole change to your rules, runs every check on all of it, and asks you once.

If one part fails, the team stops, and its page says which part and why. If the checks fail, or you send the change back, one agent goes on from what the team made. A team uses more of your plan or budget than one agent would.

With "Claude Code on your computer", one command runs the whole team: it plans, shows you the plan in the terminal, and starts the agents side by side on your own Claude plan. Nobody sits beside them, so they can read and edit files in their own copy and can run nothing. From a terminal or the API, use `tollgate:run --team` or `"team": true` in `POST /api/runs`; add `--start-at-once` or `"start_at_once": true` to skip reading the plan. The rules set how many agents may share a task: up to 8, 4 when none says, 1 for no teams ([DECISIONS.md](docs/DECISIONS.md), 0088).

### Have another agent write the tests

An agent that writes both the code and its tests grades its own work. Turn on **Another agent writes the tests first** when you start a run, for one agent or a team:

1. **One agent writes the tests** from your task. It can change nothing but tests, and there is no code for it to copy from.
2. **Tollgate locks them and tries them** without the code. A check that fails now shows that the tests ask for something new. If all of them pass already, the run's page says that they prove nothing about this change.
3. **Another agent writes the code.** It finds the tests in its copy and has to make them pass. It can't change, add or delete one.
4. **You approve one change,** with the tests and the code in it. Beside the button you see which checks failed without the code and pass with it.

If the checks fail, the tests stay as they are and only the code is worked on again. If you send the change back, the test writer reads your notes first.

Your rules say where tests are, under **Tests**. If they keep every agent from your tests, as Tollgate suggests for a new project, the start form offers **Let a test writer in**: a rule change you read and approve, after which whoever writes the code still can't touch them. The rules can also ask for a test writer in every run. It costs a second agent. From a terminal or the API, use `tollgate:run --tests-first` or `"tests_first": true` in `POST /api/runs` ([DECISIONS.md](docs/DECISIONS.md), 0089).

### Let agents learn from each other

Every agent starts from nothing, so it finds out the same things again: a command that has to run first, a setting the tests need, a place that looks right and isn't. Open **Lessons** in the menu to pass that on:

1. **An agent leaves a lesson** beside its change, in a sentence or two. Most runs have none.
2. **You approve the change** as always. If the checks fail, or you decline it, its lessons count for nothing.
3. **You keep the lesson,** in its words or yours, or dismiss it. It waits on your dashboard too, and nothing waits for it.
4. **The next agent is told,** below its task. The page shows the exact words it reads, and each run's page shows what its agents were told and what they left.

When a later run finds that a lesson no longer holds, the page says so and you decide. You can write a lesson yourself, or have Ask AI word one. Press **What if…** on the page to see what happens when the checks fail, or when a file tries to plant an order in a lesson.

Lessons are advice. They change no rule and no check, agents that review a change aren't told them, and they stay in their project, 20 at most. They work in sandboxes, in teams and with your own Claude plan. To turn them off, open **Agents and models** in the rules ([DECISIONS.md](docs/DECISIONS.md), 0091).

### Avoid the usual security holes

Most break-ins use the same few holes: a login that lets anyone guess, an admin page that only hides its buttons, a newsletter that carries anybody's links. Tollgate brings lists against them in plain words, on the **Security** page: login and sign-up, super admin and roles, customer data, marketing messages, payments, file uploads, API keys and webhooks, and forms. They work at three moments:

1. **Before the work,** the agent gets the lists your task touches. The start form shows which, and why. Add another with a click.
2. **Before you approve,** another agent goes through each point and says whether the change meets it, where, and what to do if it doesn't. You tick each open point, or press **Have the agent fix the open points**.
3. **For a project you already have,** press **Check** on the Security page. An agent reads the whole project and lists what is open, the worst first. One click starts a run that fixes a point, and you approve its change like any other.

With your own Claude plan, `tollgate:claude` offers the check when a change passes, and `tollgate:security <run>` does it later. To have an agent check every change that is about one of the lists, pick it under **Security check** in the rules, or write `{"review": {"security": {"agent": "claude-code", "approvals": 2}}}`. An open point then needs that many approvals, and so does a check that gave no answer.

Type a task under **Try it** on the page to see all three moments. An agent finds a lot and not everything, so this doesn't replace a security test by a person ([DECISIONS.md](docs/DECISIONS.md), 0106).

### Rule changes

**Rule changes take two people, except when there is only one.** While you are the only member of your organization, you approve your own rule changes, after reading what they change. Each is marked as self-approved in the database, in the organization's journal and on its page. As soon as someone else joins, a second admin is needed again, also for a change you proposed before. An organization people join through single sign-on always needs two ([DECISIONS.md](docs/DECISIONS.md), 0060). If a version would stop every run on some projects, because their code is more sensitive than it allows, its page names them before anyone approves it (0112).

### Let it start work by itself

Open **Autopilot** in the menu. It shows three switches for each project, all off until your rules turn them on:

- **Retry failed checks.** When a required check fails, the agent tries again from the same source, told the end of what the check printed, within the attempts a change gets (three unless your rules say otherwise). A change that broke a scope rule, or the same change handed in again, isn't retried.
- **Start marked tickets.** Label an issue `tollgate` on GitHub or GitLab, or a ticket on Jira or Linear, and Tollgate starts it as a build run, one at a time unless your rules allow more. Tickets written by someone outside your team, by a bot, or hiding text wait for you, on this page and the dashboard. Each ticket starts once.
- **Follow up on pull requests.** When a check fails on a pull request Tollgate delivered, or someone on your team comments on its code, the agent tries again, told so. You approve the new change, and it goes to the same pull request as one more commit. This works on GitHub, GitLab, Azure DevOps and Bitbucket. Comments from outside your team, from bots or hiding text are left out, and the run's page says which and why. If someone added commits to the pull request, Tollgate leaves it alone.

"Turn it on in the rules" opens the rules form with the switch already set. For marked tickets you then name the tracker and the agent, and runs start in your name: your budget pays, and where the rules say so, someone else approves. `./tollgate serve` looks for marked tickets every minute, with no cron entry needed; `./tollgate tollgate:start-marked` does it once. It looks at open pull requests every five minutes; `./tollgate tollgate:follow-up-requests` does that once.

**If you connected GitHub before 1.0.0-beta.2,** allow the app to read Checks and Actions in its settings on GitHub, then accept the change where it is installed. With a token instead of the app, allow it to read Actions. Without that, Tollgate still answers comments, and says on the run's page that it can't read the checks.

**With your own Claude plan, no API key needed.** Choose "Claude Code on your computer" as the agent, where your rules allow it. Tollgate prepares each run, shows it on your dashboard under "Waiting for you", and sends you a message if you set up email, Slack or Teams. Read the task on the run's page, then open Claude Code with the one command it shows. If a check fails, the same terminal offers the next attempt, told what failed. Tollgate never starts Claude Code by itself, and a run nobody opens ends after seven days ([DECISIONS.md](docs/DECISIONS.md), 0068).

Approving stays yours. Shipping a change with nobody approving it is not part of Tollgate.

### Ask AI on any page

Every page starts with questions that fit it: **What needs me now?** on the dashboard, **Explain this change** and **What should I check before I approve?** on a change that waits for you, **Which rules am I missing?** on your rules. Press one, or press **Ask AI** and use your own words. The answer stands beside the page. If it calls for a form, such as stricter rules, a run's task or notes to send a change back with, the form is filled in, and you read it and send it.

Two can answer:

- **Your own Claude Code, on the plan you have.** Press **Add the skills** once. After that, a question becomes a line to paste in Claude Code, such as `/tollgate Explain the change in run 6`. Tollgate shows what it is reading, then its answer. You can also type `/tollgate` in Claude Code without opening a page. It works for someone alone, on the computer Tollgate runs on, and reads the code of a project only where the rules allow Claude Code on your computer.
- **The chat in the panel,** with your ChatGPT plan, connected on the Accounts page, or an API key, on the Models page. It knows how Tollgate is set up, never your code, and helps you set it up, such as "connect my GitHub" or "always run my tests". A Claude plan doesn't work here: Anthropic doesn't let other products use one. Its answers count against your weekly limit or your organization's budget.

Either way:

- **It changes nothing itself.** It can't save a form, approve a change, put rules in force or start a run, and it can only suggest stricter rules.
- **It never needs a token.** Paste tokens into their own form. A message or an answer that looks like it has one is refused.
- **What a ticket or an agent wrote is marked as such** before Claude Code reads it. In a try, a ticket told the AI to call the change safe and have it approved. Claude Code told the owner about that instead. Still, read the change yourself: an AI can miss things.

[DECISIONS.md](docs/DECISIONS.md), 0061 and 0086, says what each is told and what it may fill in.

## Run it for a team

One Tollgate, on a server of yours, that everyone opens in the browser. [docs/SERVER.md](docs/SERVER.md) has the steps. In short:

```sh
docker run --rm ghcr.io/yousefkadah/tollgate/server:<version> tollgate:server-settings tollgate.example.com > .env
docker compose up --detach
docker compose run --rm server tollgate:setup
```

- **`deploy/compose.yaml`** is in every release. It brings Postgres, a certificate for your domain and a backup every day. Agents and checks run on other machines, the workers. For a few people, one Linux machine does it all.
- **People.** On the **People** page, invite someone, change what they may do or remove them. A picture shows what each role may do. Once you aren't alone, someone who gets a say in approvals or rules needs a second person's OK. You send them the link, and the second person gives them a code, so nobody can make up a colleague. With single sign-on, your identity provider does all of this.
- **Who sees which project.** A project is open to everyone in the organization, until you choose the people it is for. For anyone else it isn't there.
- **Signing in.** Turn on a second step under **Your sign-in**. API tokens are there too: each ends on a date, and you can cancel it at any time.
- **Who did what.** The **Activity** page tells it in plain words, from the journals: who approved, who changed a rule and what it was before, who let whom in.
- **Backups.** One file a day, checked and shown on the **Exports** page. `tollgate:restore` puts one back into an empty Tollgate.

What you build on Tollgate, such as the API, the evidence and your rules, stays the same in every 1.x: [docs/STABLE.md](docs/STABLE.md) says what exactly.

## Try the trust core

Needs Rust 1.85 or newer and Git 2.40 or newer. The sandbox and verification tests also use Docker, and skip without it:

```sh
cargo test -p tollgate-core
```

The integration test in `crates/tollgate-core/tests/trust_core.rs` shows the two key behaviors:

- An agent's honest fix passes, and the approval breaks if one line changes afterwards.
- A cheating agent that edits a protected test, plants a Git hook and adds a symlink is caught.

## Run the control plane locally

Needs Rust 1.99 or newer, Node 24 and Docker. `.env.example` uses SQLite; set `DATABASE_URL` to use Postgres, as production should.

```sh
cp .env.example .env
cargo run -- key:generate
cargo run -- migrate && cargo run -- db:seed
npm ci && npm run build
cargo run -- serve
```

The seeder creates an organization, `acme`, with one person per role (`chief@example.com`, `rules@example.com`, `engineer@example.com` and so on; the password is `password`). Its rules have a placeholder check, `make test`: propose a new version with your own check as the chief, and approve it as the rule approver. The rules are a form, one section each for paths, checks, approvals, agents and models, budget and proposals, and the side panel lists your changes in plain words as you go; the same rules are a tab away as JSON (0042). Then add a repository and start a run:

```sh
cargo run -- tollgate:project acme demo --repo ../my-repo \
  --image 'busybox@sha256:…' --agent-arg sh --agent-arg -c --agent-arg './agent.sh'
cargo run -- tollgate:run 1 --ticket 'Fix the bug' --as engineer@example.com
```

You land on the **dashboard**, on a **live road** (0108). Each project is a garage, each run is a truck, and the gate at the bridge is you. Trucks drive when their run goes on: from the garage to a sandbox, under the arch of your rules, through the checks to your gate, and over the bridge to GitHub or GitLab. Press anything to see more and to act:

| Press | You see | You can |
|---|---|---|
| The gate | Everything that waits for you | Open each one, to review, read or start it |
| A truck | Where the run is, how long that has taken and how long it usually takes | Review it, watch it work, or ask the AI about it |
| Turned back | What a rule, a check or a person stopped this week, and why | Try the task again, with the reason in front of you |
| A code host | The pull requests that went out, and which were merged | Open them there |
| A garage | A project's runs | Start one there, or see only that project |

After a while away, it says what happened since you last looked, and the trucks drive from where you saw them to where they are now. A change is listed as yours only if you may approve it now, by the same check as on its own page (0063), and you approve on that page, never on the road. Below the road are what the last two weeks' runs ended with, and how much of your Claude or ChatGPT plan and of the month's budget is used. The menu is down the left side: it shrinks to icons, and slides in on a phone.

With more than one project, the **project switcher** at the top of the menu narrows the dashboard, Runs, Proposals, Lessons, Structure, Security, Autopilot, Rules and Metrics to one of them. The choice stays from page to page and is in the page's link. Beside each project the switcher shows how much waits for you there and how much is under way. *All projects* gives each a card on the dashboard, those that need you first; one project's dashboard adds the projects it works with and the rules that hold there, and says when more waits for you elsewhere. Every run, proposal, ticket and rule set carries its project's mark, two letters and a color. The switcher only narrows what you may see anyway (0090).

**How it works**, beside the road, is a map of everything Tollgate connects, from where the work comes in to the look back two weeks after a merge: ten steps, which of them run by themselves, which need a person, which aren't connected yet, and what is at each now (0065). The road and the map move only where work is under way, and stay still for people who asked their computer for less motion. A browser that can't draw the road shows the runs on a flat map.

![Tollgate's live map: work comes in from GitHub, Jira and Sentry to Tollgate in the middle, which sends sealed copies to the agents, their changes to your checks and the results to you. Marks show what runs by itself, what needs a person, and how many runs are at each place.](site/live-map.svg)

*How it works, drawn from your own runs. With a tracker and a code host connected, seven of the ten steps run by themselves; a person starts the work, approves the exact change and merges it. Turn on Autopilot and marked tickets start by themselves too, which leaves approving and merging.*

The Runs page lists every run with a strip of its steps, from sealed through the scope check, verification and approval to delivery and merge. Each run's page draws the run on a map: where its agent is in the loop, what happened at each step, and beside it the loop its own rules set, such as the paths it never touches, the checks it must pass, who approves it and how many attempts it gets. Pick any step under the map to go back to it, or play the run from its start (0065). All of these refresh themselves while a run is in progress. The steps are read from the run's journal and decide nothing (0045). The other pages show their state the same way: proposals from waiting for a person to followed up, each rule set with the version in force and the ones waiting for approval, the month's model spend against its limit, and which integrations are connected, each with its service's logo (0047, 0048). The metrics page draws where the runs are, each guardrail, review load, each agent's scorecard and the audits as bars and tiles; starting a run, or a proposal, means picking a tracker, a mode and an agent from cards with their logos; and a rule version's replay shows which runs it would now stop or allow (0049).

A run names its agent with `--agent` (on the Runs page, the Agent list). `command`, the default, runs the project's command with the ticket in `TOLLGATE_TICKET`. `claude-code`, `codex` and `gemini` run Claude Code, Codex CLI or Gemini CLI headless, with the ticket on standard input: they need an image with the CLI installed (add the project with `--agent-arg claude`, `--agent-arg codex` or `--agent-arg gemini`) and a model route to Anthropic, OpenAI or Google. Each provider's key goes only to its own servers; to use another key, a proxy or your own models, name the key and its server in `TOLLGATE_MODEL_KEY_HOSTS` ([DECISIONS.md](docs/DECISIONS.md), 0084). [`images/`](images/README.md) has a pinned image for each, tested with the real CLI. `acp` runs the project's command as an Agent Client Protocol agent. The gateway refuses tools that run at the provider, such as web search or fetching a URL, because they would reach past the sandbox ([DECISIONS.md](docs/DECISIONS.md), 0025).

If you have a ChatGPT plan, Codex runs can use it instead of an API key. On **Your accounts**, sign in at OpenAI, then add the route the page offers. Only the runs you start use your plan. The agent never sees your sign-in: the gateway adds it to each request it has checked and sends it only to OpenAI. You choose how many tokens Tollgate may use in a week, and the page shows the last seven days against that limit. If Tollgate runs on another machine, the page explains how to finish the sign-in from yours. OpenAI calls this a preview and decides which plans and workspaces other apps may use: when we tried a free account, it was refused. So far only the sign-in has met the real OpenAI, and runs on a plan are tested against a faked one ([DECISIONS.md](docs/DECISIONS.md), 0058).

If you have a Claude plan and run Tollgate on your own computer, you can do a run yourself in Claude Code, signed in as you. Allow it in the rules (Agents and models, "Claude Code on people's own computers"), start a run with "Claude Code on your computer" (`--agent claude-code-local`), and paste the command from the run's page into a terminal:

```sh
./tollgate tollgate:claude
```

It opens your own Claude Code in a copy of the source, with the task. If no run waits for you, the same command asks which project and what to do, starts the run and goes straight on, so you can also begin in the terminal. Type the task and press Enter, or paste one of many lines. Where several people have an account, add `--as` and your email address. The change still waits for approval in the browser ([DECISIONS.md](docs/DECISIONS.md), 0094). Claude Code first asks whether you trust that folder. Leave with `/exit` and hand the change over. If you closed the terminal instead, your work is kept, and the same command offers to hand it over: Tollgate checks its scope, runs the checks in the sandbox and waits for approval, as for any agent. Once you handed it over you can close the terminal, and the checks go on. The run's page and the terminal say which check runs and about how long is left. A Mac stays awake meanwhile, as long as you leave its lid open (0110). It tells you to plug it in if it runs on its battery. If you leave the terminal open, it waits for your approval and then takes the change into your folder with you. On **Your accounts**, set how much of your Claude plan it may reach, in each 5 hours and in each week, such as 80%; Claude Code reports both as it works, and stops there. You are told when a limit is reached and when it has reset, on the channels you pick under **Notifications**, and nobody else is (0083). Tollgate never reads your sign-in. This agent runs outside Tollgate's sandbox, so read what Claude Code asks before you allow it, and use a sandboxed agent for tickets from people you don't trust. It has been tried with Claude Code 2.1.353 on a real Claude plan ([DECISIONS.md](docs/DECISIONS.md), 0059).

For a repository on GitHub, press **Connect GitHub** on the Integrations page. GitHub makes a private app for you with only the permissions Tollgate uses, you choose the repositories, and GitHub sends you back. There is no token to copy, and you can change the repositories or take it back on GitHub at any time ([DECISIONS.md](docs/DECISIONS.md), 0062). GitLab, Linear, Azure DevOps and Sentry connect the same way: allow Tollgate there and come back. The first time, the page walks you through telling the service about your Tollgate, which gives a public ID to paste. GitHub Enterprise, Jira, Bitbucket, PagerDuty and Datadog take a token, and the page opens the right form there. What is connected stands first on the page. Several accounts of one code host can be connected side by side, such as your own GitHub and your company's, and each project uses its own (0093). Each connection shows whose it is, what it reaches and which projects use it, and Tollgate checks it daily. **Disconnect** first names what stops, and in which projects ([DECISIONS.md](docs/DECISIONS.md), 0069 and 0092). Then add the project: on the Runs page if you work alone, or with `tollgate:project` and `--host github --repo owner/name` or `--host gitlab --repo group/project`. For Azure DevOps, give the organization's address, such as `https://dev.azure.com/contoso`, then use `--host azure-devops --repo project/repository`. For Bitbucket Cloud, give the workspace's name and an access token or API token, and use `--host bitbucket --repo workspace/repository`. Runs on it can start from a ticket on the Runs page, and approved changes arrive as pull or merge requests: ready for review if you work alone, drafts in a team, or as your rules say. Every fifteen minutes the scheduler asks the host what became of each one still open, for the metrics page's time to merge. It also flags a request merged with commits added after delivery. Every hour it audits each change merged two weeks before (0040) and follows up each proposal merged two weeks before (0044), and it reads production signals for proposals (0041). `./tollgate serve` runs these timed jobs itself, once a minute. A cron entry with `./tollgate schedule:run`, or `./tollgate schedule:work`, may run them as well, as for a Tollgate with no web server: each job still runs once a minute, because the database cache is shared (0067).

To stop a run that is queued or at work, press **Stop** on its page. Whoever started it can, and so can anyone who may decline its change. Its sandbox is killed within seconds, on this machine or on a worker, and it can't spend any more (0080).

On Linux with Docker Engine, an agent in a sandbox reaches the model gateway through a listener that Tollgate opens on Docker's bridge for that run alone, so the console stays on 127.0.0.1. If a firewall on the computer blocks containers, let `docker0` in. Rootless Docker needs `TOLLGATE_GATEWAY_HOST` set to an address its containers can reach. If nothing answers there, the run ends before its agent starts and says so. The listener is tested, but no agent has gone through it on a Linux computer yet (0081).

Agents run in Docker containers under runc by default. To keep them away from the host's kernel, install [gVisor](https://gvisor.dev/docs/user_guide/install/) or [Kata Containers](https://katacontainers.io/) for Docker and set `TOLLGATE_SANDBOX=gvisor` or `kata`. Rules can require one with `"sandboxes": ["gvisor", "kata"]`, and runs then stop on any worker without it.

To run agents and checks in [E2B](https://e2b.dev)'s hosted microVMs instead, set `TOLLGATE_SANDBOX=e2b`, `TOLLGATE_E2B_API_KEY`, `TOLLGATE_E2B_TEMPLATES` (each pinned image and the E2B template built from exactly it) and `TOLLGATE_E2B_GATEWAY_URL`, the control plane's public `https://` address, which is the only place a sandbox may reach. A run there sends E2B the code, so only rules that name `e2b` among their sandboxes accept it. Agents run as a user without `sudo`, made if the template lacks it; ACP agents can't run there yet ([DECISIONS.md](docs/DECISIONS.md), 0037).

Checks that need a database or a cache get it from the rules, never from the repository. In the Checks section of the rules, add PostgreSQL, MySQL or Redis, or any image pinned by digest, with the port it listens on, its settings and what checks get to connect, such as `DATABASE_URL=postgres://app:{password}@postgres:5432/app`. `{password}` becomes a password made for that run. Each verification starts its own services on a Docker network that reaches nothing else, not the internet, the host or the model gateway, runs every check beside them and removes them after. The run page lists the services the checks ran beside, with their images. The agent gets its own copies, never verification's, only where the rules turn on "Agents get their own copies". The local and E2B sandboxes can't keep services apart, so they refuse runs that need them ([DECISIONS.md](docs/DECISIONS.md), 0053).

To run agents and checks on other machines, set `TOLLGATE_EXECUTION=workers` on the control plane and register each machine with `./tollgate tollgate:add-worker <organization> --name build-1 --location private --max-data-class internal`, which prints its token once. On the machine, set `TOLLGATE_COORDINATOR_URL`, `TOLLGATE_WORKER_TOKEN` and, so its agents reach the model gateway, `TOLLGATE_GATEWAY_HOST` and `TOLLGATE_GATEWAY_PORT`, then run `./tollgate tollgate:worker`. Workers ask for jobs; nothing connects to them. A run's checks never run on the worker that ran its agent, so register at least two. The control plane scope-checks every change a worker sends back on its own seal, and counts a report only for the run's required checks ([DECISIONS.md](docs/DECISIONS.md), 0036).

Teams that keep policy in Git can link a policy repository on the Rules page: a code host the organization has connected, a repository, a branch and a folder holding one JSON file per rule set. Download any rule version as its file to start from what is in force. Every five minutes Tollgate reads the branch's tip, never a pull request, and each file whose rules changed becomes a draft. A draft changes nothing: a chief engineer reads how it differs and proposes it, and a second admin approves it, as for any rule change, so whoever can push to the repository can't change the rules alone. Files Tollgate can't read are listed with why, and each rule set's page says whether the version in force matches its file ([DECISIONS.md](docs/DECISIONS.md), 0055).

Compliance teams can get Tollgate's record where they keep everything else. On the Exports page a chief engineer adds a destination: Splunk's HTTP Event Collector, Datadog's log intake, Elasticsearch, any HTTPS endpoint that takes signed JSON, or an S3-compatible bucket. It gets the whole record so far, then each event within a minute or so: every run's journal events with their sequence numbers and hashes, each delivered change's signed evidence, and the organization's own chained journal of rule versions proposed and put in force, policy repositories, exports and retention. A receiver can recompute every hash and check that nothing was changed, dropped or reordered. Records are keyed by hash, so a retried delivery can be dropped as a repeat. Nothing exported holds the patch, the task, hidden text, tokens or keys; a reviewer's send-back notes and decline reasons go as written. HTTPS deliveries carry `Tollgate-Signature`, and objects in a bucket are signed with Signature Version 4. Set a retention period and a bucket with Object Lock keeps each object, in governance or compliance mode, for that long. A destination that's down backs off and never holds up a run, and the page shows how far behind each one is and why it last failed. Credentials are encrypted and never shown again ([DECISIONS.md](docs/DECISIONS.md), 0056).

Rules say who must approve in `review`. `{"review": {"approvals": 2, "sensitive": ["src/billing/**"], "require": [{"paths": ["migrations/**"], "role": "chief_engineer"}], "high_risk": {"approvals": 3}}}` asks two people to approve every change, a chief engineer to approve any migration, and three people once the change's risk score reaches 50. The run page shows the score, the reason for every point and what is still needed; delivery counts the approvals again ([DECISIONS.md](docs/DECISIONS.md), 0038).

AI reviewers are inputs to that gate, never approvers. `{"review": {"reviewers": [{"name": "security", "agent": "claude-code", "role": "chief_engineer"}]}}` has Claude Code read every verified change in its own sandbox and answer with its findings; a high finding, or no usable answer at all, means a chief engineer must approve too. Findings add to the score with their reasons and show on the run page, but nothing a reviewer says can approve a change or lower what it needs (0039).

A guide helps the person who decides. `{"review": {"guide": {"agent": "claude-code"}}}` has an agent explain every verified change on its page: what happens before and now, and what it does to speed. For a run on your own Claude plan no rule is needed: `tollgate:claude` offers one when the checks pass, and `tollgate:guide <run>` writes it later, with Claude only able to read (0072).

For a bug fix, you can see the bug before the fix and gone with it. While the checks of a run on your own Claude plan run, `tollgate:claude` asks whether another Claude should show it, and `tollgate:proof <run>` does it later. That Claude reads your task and the old code, never the fix, and writes steps that show the bug. Tollgate runs the same steps on the old code and on the new, in the sandbox of the checks. The run's page puts both side by side where you approve: what was done, what came out and what should have. It says when the bug is still there, when nobody can tell, and what the steps don't check. In a trial on ten fixes from the past of a real project, the bug showed on the old code every time, and so did all ten fixes we had made wrong on purpose. It shows that this one bug is gone and nothing more, so it counts for nothing in the approval. A bug that needs the internet or a real screen can't be shown this way ([DECISIONS.md](docs/DECISIONS.md), 0113).

When a change comes back after another attempt, its page marks what is new since the last one, and one click shows only that. In doubt a line is marked new. What you approve is always the whole change (0082).

A project's name, branch and image can be changed on the Projects page, and a project can be removed. Its history stays, and you can bring it back. In a team, whoever runs Tollgate changes a project with `./tollgate tollgate:change-project`, which also sets how sensitive its code is (0079).

Projects often use each other. On the Projects page, say which one uses which and what for, and Tollgate draws how they fit together. A change's page then names the projects that use the changed one, and its guide says what the change may mean for each. Once the change waits for approval, one click opens a run there with the task written from it, for you to read, edit and start. Nothing starts by itself (0074). The new change then waits for the first: Tollgate's check on its pull request passes only once the other one is merged, so require `tollgate` on your code host to keep the order. You approve each change by itself (0075).

On the **Structure** page, press **Study my projects** to have an agent read them together: your own Claude Code, or in the sandbox the agent your rules name, such as `{"study": {"agent": "claude-code"}}`. In the sandbox, the strictest rules of all the projects hold. It maps the parts of each project and suggests changes that would make them easier to work on, each with the reason, the places and the size. It can only read. Start a suggestion and it becomes an ordinary run for you to approve, or turn it down and say why: the next study is told, so it doesn't suggest it again. A suggestion that needs files your rules keep from agents is marked for a person to make.

Two weeks after a delivered change merges, Tollgate reads the branch it merged into and audits the approved patch file by file. Each change is either kept, reworked or reverted. The metrics page breaks that down by risk band and by risk factor, and lists the changes that weren't kept. If low-risk changes come back as often as high-risk ones, the page says the score isn't telling them apart. Audits never change the rules themselves: a chief engineer acts on them by proposing a rule change (0040).

The metrics page also keeps a scorecard for each agent on each model route, for the whole organization and for each project: what became of its build runs (delivered, sent back, declined, stopped or still going), how often a person approved its first attempt, what the audits found of what it delivered, what it spent per kept change and how long delivery took from the first attempt. Each run counts once, under the agent and route it ran with, so a change sent back on one route and delivered on another shows up on both. A scorecard with fewer than ten runs says it is too few to compare. Scorecards only report: no route or rule reads them, and choosing another agent or route is still a rule change a second admin approves (0054).

To compare another agent or model fairly, any level of the rules can name a challenger, an agent, a model route or both, and the share of build runs to send to it. Nobody picks which changes go: each change draws once, from its first run's ID and the rule fingerprint, so the same change always draws the same way, raising the share only adds changes, and every sent-back attempt stays on its side. A challenger runs only where every level allows its agent, model, data class and sandbox and the budget holds; otherwise the run takes its usual route and the journal says why. Its runs go through the same gate, and the run page and approval form say a run is a challenger's. The metrics page sets each challenger beside the usual route, over the runs in the same projects and window whose rules named it. It only reports: making the challenger the usual route is a rule change a second admin approves (0057).

Tollgate can also propose improvements from production. It reads three sources, each connected on the Integrations page, to read only:

- **Sentry** (allow Tollgate there, or give your organization's slug and an auth token): a regression test for each error the project's Sentry project resolved.
- **PagerDuty** (a REST API key): an alert for each resolved incident a person opened, since no alert caught it, and a runbook for each one an integration opened.
- **Datadog** (the site you sign in to, an API key and an application key): a runbook for each monitor that fired in the last 14 days and is OK again.

Point a project at its sources with `./tollgate tollgate:signals <organization> <project> --sentry <slug> --pagerduty <service ID> --datadog <tag>`, giving only the ones it uses, and turn each kind on in the rules' "Proposals from production" section, naming where it may write (in JSON, `{"improvements": {"tests": ["tests/**"], "alerts": ["monitoring/**"], "docs": ["docs/runbooks/**"]}}`). Every hour Tollgate reads those sources and lists the proposals on the Proposals page. The agent's task holds only a few fields: an error's message, where it happened and the application's own stack frames; an incident's title, service, urgency and times; a monitor's name, type and query. It never holds variables, source lines, request data, incident descriptions, alert details or monitor messages. Someone who may start runs reads it and starts it, and the run goes through the same gate as any other, able to change only that kind's paths. Nothing is read until the rules ask for that kind of proposal (0041, 0043).

Two weeks after a proposal's change merges, Tollgate asks its source once whether the signal came back. For a regression test, whether Sentry saw the error again. For an alert, whether a person reported another incident on the service, since that means something still reached people before monitoring did. For a runbook, whether the same incident (by incident key, or else title) or the same monitor fired again; for an incident it also records how long the first recurrence took to resolve against the original. The proposal page shows its progress from proposed to followed up and what was found. The metrics page draws one bar per kind of what became of each proposal: stayed away, came back, merged and due a follow-up, started, waiting for a person or dismissed, and lists the signals that came back. Not seen again isn't proof of a fix, and the alert check covers the whole service (0044). To run it by hand: `./tollgate tollgate:follow-up-proposals`.

Tollgate tells people when they're needed: when a change waits for someone who can approve it, a rule version waits for a second admin, a proposal waits to be started, a run Tollgate prepared waits for their own Claude Code, or a run they started fails or is blocked. It tells only the people who can act. A waiting change goes to those whose approval would count, so not to the requester where the rules need someone else. On the Notifications page, each person picks which events reach them by email, and in Slack or Teams through an incoming webhook of their own. A chief engineer can share Slack and Teams channels with the whole organization or one team, and send the same events to other systems as signed webhooks. A message carries the title, the project, the risk score, what is still needed and a link to the console. It never carries the patch, the task or hidden text, and nothing can be approved from it. Webhook addresses are encrypted and never shown or logged (0052). Email goes to the log until you choose a provider: set `MAIL_MAILER=resend` and `RESEND_API_KEY`.

Each outbound webhook request carries `Tollgate-Event`, a `Tollgate-Delivery` ID that stays the same across retries, and `Tollgate-Signature: t=<unix time>,v1=<hex>`. To check it, compute the HMAC-SHA256 of `<t>.<raw body>` with the channel's secret, compare it with `v1` in constant time, and refuse a `t` more than five minutes old.

`.env.example` sets `QUEUE_CONNECTION=sync`, which needs no queue worker: a run that a page or the API starts goes on inside `serve`, so let it finish before you stop `serve`. `tollgate:run` waits for its run. With a queue worker (`cargo run -- queue:work`), set it to `database`. `AGENTS.md` lists the development commands.

## Contributing

Issues and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md); report security issues privately as described in [SECURITY.md](SECURITY.md).

## License

[Apache-2.0](LICENSE). The application skeleton comes from the Laravel Rust starter (MIT); see [NOTICE](NOTICE).
