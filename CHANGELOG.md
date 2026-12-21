# Changelog

What changed in each release, for people who run Tollgate. [docs/DECISIONS.md](docs/DECISIONS.md) says why.

## 1.0.0-beta.1 (December 2026)

The first beta of 1.0. It has everything planned for 1.0, and one person can now set it up and use it alone.

**For one developer**

- **Set up from a link.** `tollgate:setup` prints a link that makes your account, your organization and the rules to start from.
- **Add a project from a folder.** Tollgate reads what is committed and suggests the check to run, the paths to protect and a Docker image.
- **Use your own plan.** Run Claude Code yourself, on your own computer and Claude plan, for a run that goes through the same gate. Codex runs can use a ChatGPT plan. You set how much of each week Tollgate may use.
- **Connect GitHub with one click.** No token to copy: allow it on GitHub, choose your repositories, then pick projects from the list.
- **A dashboard** shows what waits for you, what is under way and what the last two weeks brought. A guide shows the next step until you approve your first change.
- **A setup helper** on every page answers questions and fills in forms, which you read and send. It changes nothing itself.

**Reviewing changes**

- Decline a change, or send it back to the agent with notes.
- Rules can ask for more approvals, or a chief engineer, by path or by an explained risk score. AI reviewers can add to what a change needs, never lower it.
- Email, Slack, Teams and signed webhooks tell the people who can act when they're needed.
- Two weeks after a change merges, an audit shows whether it was kept. Scorecards compare agents and model routes, and a challenger can take a share of the runs.

**Running it for a team**

- Self-hosted workers, gVisor, Kata Containers and E2B sandboxes, and databases and caches for checks.
- Delivery to Bitbucket and Azure DevOps, beside GitHub and GitLab.
- Rules from a policy repository, still approved in the console, and exports of the journal and evidence to a SIEM or an S3-compatible bucket.
- Proposals from Sentry, PagerDuty and Datadog: a regression test, an alert or a runbook, each started by a person.

**Tried for real, and not yet**

- Tried: a run from an issue on GitHub, through Claude Code on a Claude plan, to a draft pull request there.
- Codex on a ChatGPT plan hasn't been tried with a plan OpenAI accepts. It refused a free account.
- The setup helper's chat has only answered through a stand-in for the AI.
- The other integrations, the model providers' APIs and E2B are tested against faked services. Kata Containers hasn't been tried.
- Nobody outside the project has reviewed the threat model yet, so don't rely on it in production.

**Upgrading from 0.1.0**

Stop Tollgate and back up your database. Unpack the new release beside the old one, copy your `.env` into it, and replace its empty `storage` folder with yours. Then run `./tollgate migrate`, and `./tollgate serve`. A database can't go back to 0.1.0 afterwards.

## 0.1.0 (18 December 2026)

An early preview: the trust core, the Docker sandbox, independent verification, the console with its rules and approvals, delivery to GitHub and GitLab, budgets and model routes, and signed evidence.
