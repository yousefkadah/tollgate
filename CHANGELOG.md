# Changelog

What changed in each release, for people who run Tollgate. [docs/DECISIONS.md](docs/DECISIONS.md) says why.

## Not released yet

- **Suggestions for how your projects are built.** On the new Structure page, your own Claude Code reads your projects together, draws the parts of each and suggests what would make them easier to change. Start a suggestion as an ordinary run, or turn it down and the next study is told why. Run `./tollgate migrate` after updating.
- **Structure studies in the sandbox.** Name an agent under *Agents and models* in the rules, and it studies your projects in Tollgate's sandbox, so no code goes to anyone's computer. The strictest rules of all the projects it reads hold.
- **Suggestions follow your rules.** A study is told which files your rules keep from agents. A suggestion that needs one says a person has to make the change, instead of offering a run that would be rejected.
- A button that starts something shows a spinner until it is done, and takes no second press meanwhile.
- Fixed: a run's page stayed empty when it offered or showed a guide to its change.
- A run's page shows the first line of a long task as its title, with the whole task one click away.
- Adding a second project leads to the Projects page, where you say which one uses which.
- **Projects that use each other.** A new Projects page draws how your projects fit together: say which one uses which, and what for. A change's page then names the projects that use the changed one, its guide says what the change may mean for each, and once it waits for approval one click opens the next run there with the task already written. You read it and start it. Run `./tollgate migrate` after updating.
- **Changes that merge in order.** A run started from a change in another project waits for that change: Tollgate's check on its pull request passes only once the other one is merged. The run's page draws the changes that belong together in merge order. You approve each one as before, and can have one stop waiting.
- **Checks from your other systems.** A delivered run's page shows every check on its pull request, such as CI, Snyk, SonarQube or CodeQL: passed, running or failed, with a link. Nothing to set up. Rules can name the ones that must pass, and then Tollgate's own check on the pull request waits for them, so your code host only has to require `tollgate`.
- **Pull requests can open ready.** If you work alone they now do, so services that skip drafts run too. In a team they stay drafts. Rules can say either, under Pull requests. Run `./tollgate migrate` after updating.
- **A guide to each change.** An agent can explain a change above its files, in two views. **Simple flow** shows what happens before and now, step by step. **Performance flow** shows what gets faster or slower. With your own Claude plan, `tollgate:claude` offers it once the checks pass, and `tollgate:guide <run>` writes it later; Claude can only read the change. A team can name an agent for it in the rules, under Review guide. It only explains: approvals and scores ignore it.
- AI reviewers are told their name, so one called `security` or `speed` looks for that first.
- **Changes you can read.** A run's change is now a list of files, code first, with line numbers, the exact words that changed, and long lines that wrap. Tick each file as you read it. Characters that hide or reorder text are shown by their code. It sits right above the approval, and Git's own text is one click away.
- **A live map.** Each run's page now draws the run: where its agent is in the loop, what happened at every step, and the rules you set for it. Pick a step to go back to it, or play the run from its start.
- **Your whole system on the dashboard.** One map of everything Tollgate connects, which of its ten steps run by themselves, which need you, and what is at each now. A second view shows every agent at once.
- While AI reviewers read a change, its run says so instead of "Waiting for approval".
- **Connect services by going there.** GitLab, Linear, Azure DevOps and Sentry now work like GitHub: press Connect, allow Tollgate there and come back, with no token to copy. The first time, the page walks you through telling the service about your Tollgate. Jira, Bitbucket, PagerDuty and Datadog don't offer this to an open-source tool, so they still take a token.
- **The Integrations page shows what works.** Each service shows whose connection it is and what it reaches. A wrong token is explained when you enter it, and Tollgate asks every service again once a day. If you connected Bitbucket before, connect it again to give its workspace.
- **Pick a repository on any code host.** Tollgate lists your repositories on GitLab, Azure DevOps and Bitbucket too, and reads the one you pick to suggest its check and protected paths.
- **Autopilot.** A new page with two switches per project, both off until your rules turn them on. **Retry failed checks** sends a change whose required checks failed back to its agent, told what failed, within the attempts a change gets. **Start marked tickets** starts open tickets labelled `tollgate` on GitHub, GitLab, Jira or Linear, in the name of whoever switched it on, one at a time by default. Tickets from outside the team, from bots or hiding text wait for a person. A person still approves every change.
- **Autopilot with your own Claude plan.** Both switches now work with Claude Code on your computer, with no API key. Tollgate prepares the run and puts it on your dashboard, you open Claude Code with one command, and if a check fails the same terminal offers the next attempt. If you chose your notifications before, tick "A run waits for your Claude Code" to hear about it.
- **Follow up on pull requests.** A third Autopilot switch, also off until your rules turn it on. When a check fails on a delivered pull request, or your team comments on its code, the agent tries again, told so. You approve the new change, and it goes to the same pull request as one more commit, on GitHub, GitLab, Azure DevOps and Bitbucket. It works with your own Claude plan too. **If you connected GitHub before,** allow your app to read Checks and Actions in its settings on GitHub, so Tollgate can see what failed.
- A failed check's run page shows the end of what it printed.
- `serve` now looks for marked tickets every minute; `tollgate:start-marked` does the same once. Run `./tollgate migrate` after updating: two migrations add what this needs.
- **`serve` runs the timed jobs itself.** Checking merges, audits two weeks after a merge, follow-ups, production signals, policy repositories and journal exports used to need `schedule:run` from cron or `schedule:work`. They now run once a minute inside `serve`. A cron entry beside it is fine: each job still runs once a minute.
- **A computer that sleeps catches up.** Audits and follow-ups ran once a day, at midnight UTC, and a laptop asleep then skipped the day. They now look every hour for what is due and not done yet.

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
