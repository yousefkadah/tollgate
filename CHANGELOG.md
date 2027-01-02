# Changelog

What changed in each release, for people who run Tollgate. [docs/DECISIONS.md](docs/DECISIONS.md) says why.

## Not released yet

**From a wish to tasks**

- **Write down what a client wants, and get a task for each project that has to change.** On the new **Wishes** page you say what should be possible afterwards, add the files it speaks of and tick the projects. An agent that can change nothing reads them all and plans the smallest version that is useful. Your own Claude Code does that on your computer, or the agent your rules name on a server. [The guide](docs/GUIDE.md#from-a-wish-to-tasks) has more.
- **Correct the plan with presses.** Choose another answer to what only you can know, take a task out, take in a piece that was left for later, or write a note for every task. If more is wrong, the agent plans again with your corrections.
- **One yes starts the tasks in order,** each once the ones it builds on are merged. Each is an ordinary run under its project's rules, and every change still waits for your approval.
- **A road shows it all:** the agent at your projects, the plan at your gate, and each task on its way. **Try an example** plays it before you write anything.
- In trials with five features that were finished long ago, the agent named the right projects for four and said nothing wrong about the code, but left out about a third of what had been needed. No change has gone this way up to its merge yet.

**Tickets**

- **Pick a ticket from a list.** A run and a wish now begin with where they come from: your own words, or a tracker with its logo. Press GitHub, GitLab, Jira, Linear or your own system, and its open tickets are there, with who has them and which already have a run. Before, you had to know a ticket's number. [The guide](docs/GUIDE.md#pick-a-ticket) has more.
- **Connect a tracker from there.** One that isn't connected says **Connect**. You allow Tollgate there and are back at the form. A wish you had begun is still written there.
- **Add a ticket to a wish that has a plan,** and the agent plans again with it.
- **In Jira and Linear not everyone sees everything.** Whoever may connect services sees all that is open. The others see the projects and teams that work here has already come from.
- It was tried with made-up trackers, and not yet with a real Jira.

**What agents get, and how they work together**

- **The Harness page is called Agents now, and answers four questions:** what does an agent read, what can it do, what is closed to it, and who checks it. At the top it says whether the project is ready, and if not, what to fix first. [The guide](docs/GUIDE.md#see-what-an-agent-gets) has more.
- **Let Claude shorten it.** If a `CLAUDE.md`, `AGENTS.md` or `GEMINI.md` is too long for an agent, one press opens a run that writes a short one. Tollgate first moves the old text into a file beside it, word for word, and says on the run's page that it is still there. The run can change those two files and nothing else, and you approve the new text like any change. [The guide](docs/GUIDE.md#let-claude-shorten-a-long-instruction-file) has more. It was tried with made-up files, and not yet with the real Claude Code.
- **A run's page shows who works on the task:** a planner, a tester, the coders, Tollgate with your checks, the checkers and you, with a truck that carries the work from one to the next. Beside it stands **What they told each other**, from the task to your approval. It works without WebGL, and on a phone.
- **Watch a made-up task before you start one.** The Agents page plays how agents share the work, and what happens when a mistake is found.

**Starting a run**

- **Your own Claude Code can only look at something.** Choose **Analyze** with **Claude Code on your computer**. It reads the code by itself, can change nothing and run nothing, and its report comes to the run's page. Before, only an agent with an API key could do that. If any file changed all the same, Tollgate refuses the report.
- **Start a run from a report.** Tick the points you want fixed, add a note to each if you like, and press **Fix these points**. The form opens with the task written from them, and nothing starts before you read it. The report then shows which points have a run and how it stands.
- **Start from is filled in.** It shows the project's own branch, such as `develop`, and follows when you choose another project.
- **Start run no longer stands still for big projects.** The run's page opens after a few seconds, and Claude Code begins by itself once Tollgate has the code. It used to take up to half a minute.

**Adding a project**

- **You don't have to guess how a project is checked.** When you add one, press **Let Claude fill this in**. Your own Claude Code reads the code, its packages and its CI workflow, and writes down the checks, the image they run in and what no agent may touch. Tollgate then builds the image, runs the checks, and runs them again with the code broken. What fails goes back to Claude Code, up to three times. You see each step on the Projects page, can stop it, and nothing is added until you read it and say so. It works for a folder and for a repository on GitHub or another code host that you connected. It needs no terminal. [The guide](docs/GUIDE.md#let-your-claude-code-prepare-your-projects) has more.
- **A prepared project whose checks fail has a button to fix it,** also one that you prepared in a terminal.
- **Tollgate knows a Flutter app now,** and says that it has no guess for its checks. It used to suggest `npm test` if there was a `package.json` as well.
- **The Models page says that your Claude plan needs nothing there.** You choose Claude Code when you start a run.

**Your own system as a tracker**

- **Start a run from a ticket in the CRM or tracker that your company built.** Give the address where it describes its API (OpenAPI), or of its server for AI tools (MCP), allow Tollgate there, and you come back connected. If Claude or ChatGPT can already use your system, it has such a server. The Integrations page says what else it needs, for you to show to whoever runs it. [The guide](docs/GUIDE.md#a-system-you-built-yourself) has it in full.
- **It can have its own name and logo.** Set `TOLLGATE_SYSTEM_NAME`, `TOLLGATE_SYSTEM_URL` and `TOLLGATE_SYSTEM_LOGO`, and it stands among the trackers like Jira does. One press connects it, and nobody types an address.
- **Its open tickets and tasks are listed** when you start a run or write a wish, with who has them, when they are due and which already have a run. Search, or type a number, and press the one you want.
- **Tollgate only reads there.** It uses the requests that only fetch something, or the tools that say they only read, and only those whose names say that they list or show tickets. From an API it asks for the permissions to list and read tasks alone. It sees what the person who connected it sees.
- It was tried with a made-up system only. Nobody has connected a real one yet.

**Signing in**

- **Your team can sign in with their work account at Microsoft,** the one they use for Outlook and Teams. A chief engineer sets it up under **People**: the page says what to press at Microsoft and gives each value to copy, and there is no secret. Where several people work, a second one agrees to it. Someone new sees nothing until you give them a role. Whoever's account is closed at Microsoft is out within 12 hours. [The guide](docs/GUIDE.md#sign-in-with-microsoft) has it in full. For more than your own computer, Tollgate has to run on a server with `https`. It was tried with a stand-in for Microsoft, and with no real company yet.
- **Your developers can sign in with GitHub,** with the account they already use for your code. Only members of your organization there come in. A chief engineer presses **Set it up** under **People** and then three buttons at GitHub, and copies nothing. It stands beside Microsoft or alone, and the same rules hold. Someone you take out of the organization is out within 12 hours. [The guide](docs/GUIDE.md#sign-in-with-github) has it in full. It was tried with a stand-in for GitHub, and with no real organization yet.
- **The foot of the menu is smaller.** Your accounts, Your sign-in and Log out are behind the three dots beside your name, and the setup's progress stands right above it. More of the menu shows at once.
- **An eye shows the password you typed,** wherever Tollgate asks for one. It is hidden again when you press the eye or send the form.

**Fixed**

- **Nobody is asked to approve a report any more.** After a run that only analyzed, the setup list said "Approve your first change", though there was none. It now leads to the report, and from there to the first change.
- **A page that was open during an update goes on.** It used to stand still after it, and showed what was true before without a word. Now it loads itself again. If you typed something there, it asks you first.
- **One press on Connect starts one sign-in.** The button worked again before the service's page was there. A second press started another sign-in, and the service could then refuse the first.
- **A connection isn't lost any more when you leave the page at the wrong moment.** Many services give Tollgate a new key every few hours and end the old one. If you closed the page or pressed something else right then, the new key could get lost, and you had to connect the service again. The same went for a ChatGPT sign-in.

## 1.4.0 (December 2026)

You need the terminal much less now: a button on a run's page starts your own Claude Code, and services connect with one press instead of a copied token. For a bug fix you see the bug on the old code and gone on the new, before you approve. Every run has a road of its own, and a new page shows what each agent is given. A person still approves every change.

**If you made an app for Tollgate on a GitLab server of your own,** add one address to it before you connect that server again. The page shows it. Each server now sends you back to a page of its own, so an answer can never be taken for another server's. What is connected goes on as it is.

**Connect more services with one press**

- **Jira, GitLab, Linear, Sentry and Datadog connect with one press.** Tollgate opens them, you allow it there, and you come back connected. There is no token to make or copy, and nothing to set up first. For Datadog you press the address you use. On a server, Sentry shows a short code to allow instead of sending you back. GitLab and Linear know the Tollgate on your own computer, and Linear only at its usual port, 8000. Anywhere else you tell them about your Tollgate once, and the page shows how.
- **Bitbucket and Slack do too, on your own computer.** At Slack you choose the channel, for yourself or for your team, instead of pasting its address. Both let only an app with a secret sign people in, so this goes through [a small server of ours](https://github.com/yousefkadah/tollgate/tree/main/sign-in-server) that keeps the secret. It stores nothing, and your code and your messages never pass through it. Whoever runs Tollgate as a server registers apps of their own once.
- **Then press which Sentry project is yours.** The project's page lists what Sentry, PagerDuty or Datadog has, with the one called like your project on top. It used to take a command with the right ID. The page shows what is still missing before Tollgate proposes anything, and one button for the next step. If your rules don't ask for it yet, that button turns it on in them, for you to look at and approve. **Look now** reads at once instead of within the hour, and a look that failed is now said there.
- **If your rules ask for a proposal that nobody could write, the page says so.** Rules can ask for a regression test and protect every test. An agent then worked for nothing, because its change was refused. Now the project's page and the proposal name the rules that are in the way and lead to them, and such a proposal can't start before they change.
- **If you have several Jira sites, or are in several Sentry organizations or Bitbucket workspaces, Tollgate asks which one it may use,** and connects nothing before you say so. A service that is connected never moves to another one by itself, also not when you sign in with the wrong account. Until now, someone in several Sentry organizations couldn't connect it without a token.
- **Your company's own GitHub connects like github.com does:** a GitHub Enterprise server, or an address that ends in `ghe.com`. It used to take a token.
- **PagerDuty connects by allowing it there** too, once somebody has told it about your Tollgate. The page says how. Whether your account is in the EU, it finds out by itself.
- **The Integrations page says what a press does.** An arrow means that it takes you straight to the service. "Set up once" means that the service has to know your Tollgate first.
- **A connection that stopped working offers both ways on its card:** connect it again, or use a token. And if Tollgate can't reach your company's GitHub, it says so before you make an app there.
- **Tokens still work,** and so do the addresses of Slack channels. What you connected with one stays as it is, and you can go on without our small server. A Jira server of your own and Datadog's sites for governments take nothing else.
- Jira goes through Atlassian's server for AI tools, because Atlassian lets apps without a secret in only there. A company's administrator can switch that off. Tollgate searches, reads and comments on issues there, and nothing more. It also sees whose account it is and which sites that reaches.

**See what your agents get**

- **A new page, Harness, draws each project as a road:** what its agents are told, what they can use, what keeps them in, who checks them and what came of it. Send an agent along and read what waits at each stop.
- **It says what an agent really reads,** which depends on how it starts. In a terminal and in the sandbox, Claude Code reads your `CLAUDE.md` itself. Started with the button on a run's page, it gets the same instructions from Tollgate, with your task. A file that is too long stays out there, and the page says so.
- **It points out instructions that are too long.** Claude Code itself warns from 40,000 characters on, and Codex stops reading after 32 KB.
- **A change that touches what later agents are told says so where you approve it,** and leads to the line. The same goes for agents' settings and hooks, which can start programs on your computer.

**Start Claude Code from the page**

- **A button on the run's page starts your own Claude Code,** on the Claude plan you have. You need no terminal for it any more. Choose "It works by itself" when you start a run, and it begins with the run. You see what it reads, changes and says, and you can close the page.
- **It can't run a command.** Nobody sits beside it to allow one, so it can only read and edit files, in its own copy of the project. Tollgate runs your checks once it is done.
- **It goes on by itself** where your rules retry failed checks, told what failed. A change you send back goes on the same way, and so does a team once you started its plan. You still approve every change.
- **Stop it whenever you like.** What it did is kept, and it goes on from there, or starts over if you say so. What you add to the task once is told to every attempt after it, and the page lists it. You can go on with the same run in a terminal, and back on the page.
- **If it stops before it is done, the page says why and you get a message:** it has a question, it isn't signed in, your plan has nothing left, or it changed a file your rules keep from it. That file is put back before it goes on.
- **What it says when it is done stands above its change,** marked as its own words. It often says what it left open.
- **Only your press starts it,** and only on a Tollgate where you have the one account. A marked ticket waits until you have read it. With more accounts, on a server, or whenever you want to talk with it while it works, the command for the terminal is there as before.

**See the bug before the fix, and gone with it**

- **For a bug fix, the run's page shows the bug on the old code and on the new,** side by side where you approve: what was done, what came out and what should have. Until now you saw a change and green checks, and the checks had been green with the bug in the code.
- **Another Claude writes the steps, and never sees the fix.** It reads your task and the old code and can change nothing. Tollgate runs its steps on both in the sandbox of your checks, without a network and with a database of their own if your rules name one. If the bug doesn't show on the old code, the steps say nothing about the fix, and Claude gets one more try.
- **It says so when the bug is still there,** and when nobody can tell. Steps that crash or stop halfway never count as a fix. What the steps don't check stands beside them.
- **It takes a few minutes and a little of your plan,** and only if you say yes. `tollgate:claude` asks once, while the checks run. `tollgate:proof` and the run's number does it later. You can close the terminal meanwhile.
- **It counts for nothing in the approval.** You read both results and decide. The journal and the signed evidence keep it, in a new field, `proof`. So far it is for runs on your own Claude plan. A bug that needs the internet or a real screen can't be shown.

**Every run has a road of its own**

- **The run's page shows the task as a road,** like the dashboard's. Everyone who works on it has a yard: the agent that plans, the one that writes the tests and each one that writes code. Those that read the change have a desk. Trucks carry the work from one to the next, through your rules and checks to your gate, live while the run goes on. It takes the place of the map there.
- **Press an agent to see what went through its hands:** what it got, which files it may change, what it handed over and what it never sees.
- **Play it.** Watch a run again from its start, or see how one that is still under way will go. The plan of a team plays on the same road before you start it.
- **Ask "What if".** The road plays what the run's own rules do when an agent changes a protected file or a test, when the code is wrong, when you send it back, or when a line changes after your yes. It says the whole time that this didn't happen.
- You approve where you did before, beside the exact change and never on the road. On a phone the view goes along with the truck. A browser that can't draw the road shows the flat map.
- The [website](https://yousefkadah.github.io/tollgate/#network) has such a road to play with.

**One command after you approve**

- **`tollgate:take-home` goes all the way with you,** for a project in a folder: onto a branch, committed, pushed, on to the pull request, and once that is merged, back to your main branch with the newest code. It used to take five commands from the run's page. It shows each Git command and asks before it runs it. Leave whenever you like, and the same command goes on from there.
- **The terminal can wait for your approval.** After `tollgate:claude` hands a change over and its checks pass, it goes on with the same steps as soon as you approve in the browser. Ctrl+C leaves, and approving stays in the browser.
- **It does nothing nobody said yes to.** Without a person at the terminal it changes nothing. If a file isn't as you approved it, it names the file and asks first. A hook of your repository runs as it does for you, but doesn't see Tollgate's keys.
- The run's page shows this one command first, and each step's own Git command below it. Once the change is merged, it says if your folder is still on the run's branch, and how to get back.

**Six things that surprised people**

- **Rules say which projects they would stop, before you approve them.** Rules can name the most sensitive code agents may work on. On a project above that, no run starts any more, and nothing said so until the first one failed. Now the version's page names those projects in a picture, the button says "Approve and stop …", a ready rule pack says it on its card, and a replay counts it.
- **The folder check also looks at files nobody staged.** If the change is in your folder and Git doesn't have it staged, the page used to offer the same command again, which failed. Now it sees the change there and stages exactly what was approved. Later edits of yours stay in the files.
- **Disconnecting Jira or Linear says what stops.** It said "Nothing" if no list was watched for marked tickets, although people gave their runs tickets from there. Now it names the projects that had one in the last 90 days, and says that no run can be given one any more.
- **The run's page names the people who can still approve.** It used to name only a role, such as a chief engineer. If nobody is left who can, it says so and what to do.
- **The signed evidence has the role of everyone who approved,** in a new field, `role`. Nothing that was there changed.
- **The ready rule packs know files by their name.** The healthcare pack protected only folders named exactly `phi`, `consent` and `audit`, so `consent.rs` or `audit_log/` was open. It now covers files and folders with these words in their names. The payments pack does the same for ledgers, settlements and PCI, and the infrastructure pack for production and IAM files, such as `iam.tf`. If you added one of these packs before, its rules stay as they are: compare them with the pack and propose the paths you want.

**Also new**

- **A Mac on battery is told to be plugged in** while an agent or checks work on it, on the run's page and in the terminal. Below 30% the page says so more clearly.
- After you approve a change to a project in a folder, the page no longer says that Tollgate is delivering it. It says that the change isn't in the folder yet.
- While the last seconds of the checks run, the terminal says "Any moment now", as the page does.
- On a phone, the words over the dashboard's road no longer run into each other.
- How to use Tollgate has a guide of its own, [docs/GUIDE.md](docs/GUIDE.md), in the order you need it. It used to fill the README. Every download brings the guides along, in `docs`.
- The agents of a team on your Claude plan say how much of it is used while they work, and stop at your share. So far only a Claude Code with someone beside it did.
- What an AI writes is laid out for reading, with its titles, lists and code. Nothing in it can be clicked, and hidden characters show.
- The list of runs counts a run that waits for you to start your Claude Code under "Waiting for a person". It used to say "In progress".
- For development without a sandbox: a check that takes too long now ends with everything it started, on Ubuntu 24.04 too.
- A button that turns something on in your rules goes on from a version that still waits for approval, so approving one doesn't take back the other. You can start from the version in force instead.
- Claude Code and Anthropic have plain signs of our own instead of their logos, which may be shown only with Anthropic's permission.

**Fixed**

- **Connecting GitHub or another service no longer gets lost on the way.** Now and then you came back from there and were told to start again, because a page that asked for news at the same moment had wiped out what you had started.
- **A connection you make again stays as you made it,** also if Tollgate was just renewing the old one.
- **After you connected a service, you come back to the organization it is for.** If you manage several, you came back to the first one, where nothing seemed to be connected.
- **The Notifications page saves what you choose.** It refused more than five of the eight kinds of events for email, Slack or Teams, and didn't say so. All eight are on for email at first, so nobody could change anything there before switching three off. Shared channels had the same limit.
- **"Let a test writer in" opens only tests.** If your rules protected a whole app with its tests, the change it filled in would have opened all of it to the test writer. Now it names that path, and you decide what in there stays protected.
- **Two weeks after a merge, Tollgate asks the PagerDuty service or Datadog tag the proposal came from.** If the project had another one by then, it asked that one.
- One error that Sentry couldn't show kept the ones after it from being proposed. Of Datadog's monitors with a tag, Tollgate read the first 100, and now reads 1,000. With pasted Datadog keys it follows no redirect.
- **The hint for Microsoft Teams names the way that works.** Microsoft switched off the old incoming webhooks in May 2026. The addresses Teams' own Workflows give out work, as before.

**Tried for real, and not yet**

- The button for Claude Code was tried with the real one, on a real plan and made-up projects, also with a team. The steps that show a bug were tried on ten old bug fixes of a real project. Neither has been through somebody's daily work yet.
- Jira, Linear, Bitbucket and Slack were connected with real accounts. Nobody has started a run from a real Jira issue yet. GitLab, Sentry, Datadog, PagerDuty and a company's own GitHub were tried only with stand-ins that answer as each service does. No change has gone to a real Bitbucket yet.
- The roads were tried in Chrome's engine on a Mac, at desktop and phone size. Safari, Firefox and a real phone are still to come.
- What 1.3.0 hadn't tried is still so, and nobody outside the project has reviewed the threat model yet.

**Upgrading from 1.3.0**

Stop Tollgate when no run is at work, and back up your database. Unpack the new release beside the old one, copy your `.env` into it, and replace its empty `storage` folder with yours. Then run `./tollgate migrate`, and `./tollgate serve`. On a server, [docs/SERVER.md](docs/SERVER.md) has the steps. The database gets new tables and columns, so to go back to 1.3.0, put your backup back. Your rules, settings and connections stay as they are.

## 1.3.0 (December 2026)

A run's page goes along from the checks to the merge. It says how long the checks still take, and after you approve, the one step that comes next. The checks no longer need your terminal, and a Mac stays awake for them. A person still approves every change.

**See what is left after you approve**

- **The run's page goes along until the change is merged.** For a project in a folder, it shows the way of the change: in the folder, committed, pushed, merged. It looks in the folder, ticks off what is done and gives you the one command or button that comes next. When nothing is left, it says so.
- **A button opens the form for the pull request** on GitHub, GitLab, Bitbucket or Azure DevOps, with the branches filled in. The page says what is left there: create it, merge it, then fetch. If you work alone, you can merge in the folder instead.
- **It tells you when a file isn't as you approved it,** for example after a later edit or a formatter.
- Tollgate only looks: it changes nothing in your folder and doesn't go online for it. After a merge on the code host, one `git fetch` lets it see that.
- Ask AI knows what is left, too.

**See how far the checks are**

- **The run's page says which check runs and about how long is left.** It goes by how long each check took in that project's last runs. A check that failed shows at once, and so does one that takes much longer than usual. The live road and Ask AI say the same.
- **You can close the terminal.** After you hand a change over with `tollgate:claude`, the checks used to end with the terminal, and began again from the start minutes later. Now they go on without it, also after Ctrl+C.
- **A Mac stays awake while an agent or checks are at work on it.** It doesn't fall asleep by itself any more. Leave its lid open, though: a closed Mac sleeps whatever Tollgate does, and the page and the terminal say so. `TOLLGATE_STAY_AWAKE=false` turns this off.
- **Checks that stand still say so.** If the computer slept, the page tells you for how long. If nothing is heard from the checks for a minute, it says that instead of "running".

**Fixed**

- On the dashboard, a long task name made the panel beside the road scroll sideways.
- The dashboard stayed empty if the browser had kept something about the road that this version doesn't know.

**Tried for real, and not yet**

- The steps after the approval went along with one real change, from a folder on a Mac to its merge on GitHub. The forms of GitLab, Bitbucket and Azure DevOps haven't been opened for real yet.
- The time left, the closed terminal and checks that stand still were tried on a Mac with made-up runs. A real run whose Mac falls asleep, and a lid that closes, are still to come.
- What 1.2.0 hadn't tried is still so, and nobody outside the project has reviewed the threat model yet.

**Upgrading from 1.2.0**

Stop Tollgate when no run is at work, and back up your database. Unpack the new release beside the old one, copy your `.env` into it, and replace its empty `storage` folder with yours. Then run `./tollgate migrate`, and `./tollgate serve`. On a server, [docs/SERVER.md](docs/SERVER.md) has the steps. The database is the same as in 1.2.0, so you can go back to it. Your rules and settings stay as they are.

## 1.2.0 (December 2026)

The dashboard is a live road now: your projects, the agents at work and what waits for you, in one picture you can press. A run that was turned back says why and can be tried again. A person still approves every change.

**A live road on the dashboard**

- **See your work drive.** Each project is a garage, each run is a truck, and the gate at the bridge is you. Trucks drive from a sandbox under your rules and through the checks to your gate, and over the bridge to GitHub or GitLab once you approved.
- **Press anything.** The gate lists what waits for you. A truck says where its run is and how long it has been there, and for an agent at work and for the checks how long that usually takes. A garage starts a run in that project. Questions for the AI are one press away.
- **See why something stopped, and try again.** What was turned back stays a week with its reason. **Try again** opens the start form with the task filled in, for you to change, and takes it off the list once you start.
- **See what you missed.** After a while away, the dashboard says what happened since you last looked.
- It works on a phone, fills the window if you like, and has a night view. You still approve on the run's own page, never on the road.

**Fixed**

- The dashboard said "just now" about a change delivered long ago, as long as its pull request was open, and counted it as done this week.
- **A rename in letter case alone also comes back from another machine and works in a team.** On a Mac a folder renamed from `Docs` to `docs` by an agent on another machine was refused as another tree. In a team, an agent that renamed its own file this way was told that two agents had changed it.

**Tried for real, and not yet**

- The road was tried with made-up projects, in Chrome's engine on a Mac, at desktop and phone size. Safari, Firefox and a real phone are still to come.
- The letter-case fixes were tried on a Mac with test repositories, not yet with a worker on another machine.
- What 1.1.0 hadn't tried is still so, and nobody outside the project has reviewed the threat model yet.

**Upgrading from 1.1.0**

Stop Tollgate and back up your database. Unpack the new release beside the old one, copy your `.env` into it, and replace its empty `storage` folder with yours. Then run `./tollgate migrate`, and `./tollgate serve`. On a server, [docs/SERVER.md](docs/SERVER.md) has the steps. To go back to 1.1.0, put your backup back. Your rules and settings stay as they are.

## 1.1.0 (December 2026)

Ready security lists: what keeps a login, a super admin or a newsletter safe goes to the agent with its task, and another agent holds the change against it before you approve. Big repositories are much faster, and files that move or change the case of their name are delivered. A person still approves every change.

**Ready security lists**

- **A new page, Security,** has what keeps eight kinds of features safe, in plain words: login and sign-up, super admin and roles, customer data, marketing messages, payments, file uploads, API keys and webhooks, and forms. Type a task there to see what would happen with it.
- **Agents get the list their task needs.** Write "add a login page" and the agent reads how to do it safely before it starts. The start form shows which lists it gets and why, and you can add one.
- **Another agent holds the change against the list** and shows each point as met or open, with the file and what to do. Tick each open point before you approve, or send them all back with one click. With your own Claude plan, `tollgate:claude` offers it, or run `tollgate:security` later. In the rules, **Security check** names an agent that does it every time, and says how many people an open point takes.
- **A check-up for a project you already have.** It lists what is open, the worst first, and a click starts a run that fixes it.
- An agent finds a lot and not everything. This doesn't replace a security test by a person.

**Big repositories**

- **A run's page opens at once.** While a change waited for approval, every look at its page read the whole repository again. With 33,000 files that took 5 to 9 seconds. Now it takes about a tenth of a second.
- **Approving answers while the change is delivered.** The page used to wait for the delivery. When that took more than 30 seconds it said "the request took longer than 30s to handle", although the approval counted and the change was delivered. Now the page shows the delivery as it happens.
- **Reading a repository is three to four times as fast**, which also shortens getting a run's code ready and delivering its change.
- **A run's change is ready for its checks sooner.** Once the agent was done, working out the exact patch took one to two minutes with 33,000 files, even for one changed line. Now it takes about 5 seconds, and the patch is the same, byte for byte.
- An approval checks what it did before: every file, when you approve and again before the change is delivered. If the source was changed on disk meanwhile, approving says so.

**Moved and renamed files**

- **An agent may put a file where a folder was.** Such a run used to fail with "File exists" once the agent was done.
- **An agent may rename a file or folder in letter case alone,** such as `Foo.rs` to `foo.rs`. On a Mac such a run used to fail with "File exists" or because the patched tree was another. The command that puts the change on a branch in your own repository works for it too.
- **A moved file is delivered to GitHub and GitLab.** They list a file that moved once, so Tollgate counted fewer files than you had approved and stopped the delivery.
- **Your own Git attributes no longer count.** A line such as `* text eol=lf` in `~/.config/git/attributes` could change a run's patch.

**Tried for real, and not yet**

- The security check and the check-up were tried with made-up answers, not yet with a real model.
- The times for big repositories were measured on a made-up one with 33,000 files, on a busy Mac.
- Moved files were delivered to stand-ins for GitHub and GitLab, not yet to the real ones.
- A rename in letter case alone may still be refused in two cases: a folder that comes back from a worker on a Mac, and a file renamed by one agent of a team. We are checking both. Nothing wrong is delivered.
- What 1.0.0 hadn't tried is still so, and nobody outside the project has reviewed the threat model yet.

**Upgrading from 1.0.0**

Stop Tollgate and back up your database. Unpack the new release beside the old one, copy your `.env` into it, and replace its empty `storage` folder with yours. Then run `./tollgate migrate`, and `./tollgate serve`. On a server, [docs/SERVER.md](docs/SERVER.md) has the steps. A database can't go back to 1.0.0 afterwards. Your rules stay as they are: no agent checks the security points by itself until they name one.

## 1.0.0 (December 2026)

The first stable release. A whole team can use Tollgate now: invite people in the browser, choose who sees which project, and read who did what on one page. It runs on a server of your own with one Compose file and a backup every day. What you build on it goes on working in every 1.x. A person still approves every change.

**People**

- **Invite people in the browser.** A new page, **People**, shows who belongs, what each may do, and who has a second step at sign-in. Invite someone, change their role or remove them there. A picture beside each role shows what it may do.
- **Someone with a say takes two people.** Once you aren't alone, making someone an engineer, a rule approver or a chief engineer needs another person's OK. You send the link, they give the code, and the new person needs both. Viewers and auditors take one person.
- **Whoever is removed is out at once,** with their tokens and the invitations they made.
- **Choose who sees a project.** On a project's page, limit it to the people you pick. For anyone else it isn't there: not in a list, a number, a notification or the API.
- At the terminal, `tollgate:invite` lets someone in and `tollgate:reset-password` helps whoever is locked out.

**Signing in**

- **A second step after the password,** with an authenticator app and eight codes to put away. Turn it on under **Your sign-in**.
- **API tokens end,** after 90 days unless you say otherwise, and a year at most. **Your sign-in** lists yours, with a button to cancel each.
- **Single sign-on is asked again every 12 hours** (`TOLLGATE_SSO_HOURS`). Whoever signs in through it no longer uses a password, and `TOLLGATE_PASSWORD_SIGN_IN=false` turns passwords off for everyone.
- **A new address, another key or more sensitive code on a model route** needs a second person who approves rules. Runs keep the old values until then.

**Who did what**

- **A new page, Activity,** tells it in plain words: who approved a change, who changed a rule and what it was before, who let whom in. Narrow it to a person, a project or a time. It reads the journals, and says so if one was changed.

**On a server**

- **An image and a Compose file.** Three commands bring up Tollgate with `https` on your domain, Postgres and a backup every day. Agents and checks run on other machines. For a few people, one Linux machine with a service is enough. [docs/SERVER.md](docs/SERVER.md) has both.
- **Backups.** `tollgate:backup` puts everything in one file while Tollgate runs. Set `TOLLGATE_BACKUP_DIR` and there is one a day, and those of the last 14 days stay. The Exports page shows them, and your dashboard says when they stop.
- **`tollgate:restore`** puts one back into an empty Tollgate. It checks the file first and never writes over anything. Then it waits: nothing starts or leaves by itself until a chief engineer presses **Go on from here** on the dashboard, so you can try a backup while the real Tollgate is at work.
- **Agents reach their model with `APP_ENV=production`.** Before, the server didn't answer to the name they call it by.

**What stays the same from now on**

- **[docs/STABLE.md](docs/STABLE.md) says what you can build on** in every 1.x: the API, the evidence, the rules, the settings and commands, and updates.
- `GET /api/version` answers with Tollgate's version, and needs a token.

**Tried for real, and not yet**

- The server's image and Compose file were started, used, backed up and restored on one computer, not yet on a server on the internet or with workers on other machines.
- Nobody has used the People page with a real team yet, or single sign-on with these rules against a real identity provider.
- What the betas hadn't tried is still so: several accounts on one code host, an agent that writes the tests first and lessons for the next run with a real model, an agent that reaches its model on a Linux computer, connecting GitLab, Linear, Azure DevOps and Sentry by going there, pull requests followed up anywhere but GitHub, Codex on a ChatGPT plan, the setup helper's chat, E2B, Kata Containers and the model providers' own APIs.
- Nobody outside the project has reviewed the threat model yet.

**Upgrading from 1.0.0-beta.4**

Stop Tollgate and back up your database. Unpack the new release beside the old one, copy your `.env` into it, and replace its empty `storage` folder with yours. Then run `./tollgate migrate`, and `./tollgate serve`. A database can't go back to beta.4 afterwards.

- API tokens you have made end 90 days after the update. Make new ones before that.
- With `APP_ENV=production`, Tollgate answers only the host in `APP_URL`. Name any others in `TOLLGATE_HOSTS`. Behind a web server or a load balancer, name its address in `TOLLGATE_TRUSTED_PROXIES`.
- With single sign-on, people who have come through it can't use a password anymore.

## 1.0.0-beta.4 (December 2026)

The fourth beta. One command in your terminal asks what to do, starts the run and opens your own Claude Code. Your own GitHub account and your company's can be connected side by side, and each project uses the right one. A person still approves every change.

**Start in the terminal**

- **`tollgate:claude` starts a run when none is waiting.** It asks for the project and the task, gets the code ready and opens your Claude Code. Before, it only said that no run was waiting.
- **Type the task or paste it.** Enter sends it, and a paste of many lines arrives in one piece. Text a reader wouldn't see is shown first, and left out.
- **It says what is in the way** when nothing can start: no project, rules that don't allow it, a missing check, or code it can't read, with the page that solves it.
- The page **Your accounts** has the command to copy. Where several people have an account, `--as` says who you are.
- You still read and approve every change in the browser.

**Several GitHub accounts**

- **Your own account and your company's, side by side.** Press **Connect another GitHub account** on the Integrations page. The first stays connected, with its projects. It works for GitLab, Azure DevOps and Bitbucket too.
- **Each project uses its own account** to read its code and deliver its changes, and never another. The Projects page shows which. **Change** on a project moves it to another account that can read it.
- **Add a project from the account it is on.** Pick the account, then one of its repositories.
- **Disconnecting one account leaves the others alone.** The Integrations page lists the projects that have no account now, with a button to choose one.
- On the console, `tollgate:project` takes `--account` when several could be meant.
- Your connections and projects stay as they are when you update: each project keeps the account it used.

**Tried for real, and not yet**

- Starting a run in the terminal was tried in a real terminal on a Mac, on made-up projects and with a stand-in for Claude Code. The runs it opens have worked with the real Claude Code before.
- Several accounts side by side have only met a stand-in for GitHub, not two real accounts.
- What the earlier betas hadn't tried is still so: an agent that writes the tests first and lessons for the next run with a real model, an agent that reaches its model on a Linux computer, connecting GitLab, Linear, Azure DevOps and Sentry by going there, pull requests followed up anywhere but GitHub, Codex on a ChatGPT plan, the setup helper's chat, E2B, Kata Containers and the model providers' own APIs.
- Nobody outside the project has reviewed the threat model yet, so don't rely on it in production.

**Upgrading from 1.0.0-beta.3**

Stop Tollgate and back up your database. Unpack the new release beside the old one, copy your `.env` into it, and replace its empty `storage` folder with yours. Then run `./tollgate migrate`, and `./tollgate serve`. A database can't go back to beta.3 afterwards. There is nothing else to do: each project keeps the account it used.

## 1.0.0-beta.3 (December 2026)

The third beta. Several agents can share one task, another can write the tests first, and each run starts with what earlier ones learned. Your own Claude Code prepares your projects and answers on every page, and one switcher keeps many projects apart. A person still approves every change.

**A team on one task**

- **Several agents share a big task, and you approve one change.** When you start a run, choose **A team** instead of **One agent**. One agent, the lead, reads the code and plans who does what. You read the plan, change what you like, and start it. The agents work at the same time where they can, each in its own copy, and each may change only its part. Tollgate puts the parts together into one change, holds all of it to your rules, runs your checks on all of it, and asks you once.
- **Watch it happen.** The run's page draws the team: who has which part, where each one is, and what they made together. Press **See how it will go** before you start the plan, or play the run from its start afterwards.
- **With your own Claude plan,** one command does it all: `./tollgate tollgate:claude` has Claude Code plan, shows you the plan, and runs the agents side by side. They can read and edit files in their own copy, and can run nothing.
- **When something goes wrong,** a part that fails stops the team, and stopping one agent stops them all. After failed checks or notes from you, one agent goes on from what the team made.
- **Your rules set how many may share a task,** under **Agents and models**: up to 8, 4 when no rule says, or 1 for no teams.
- A team uses more of your plan or budget than one agent. It suits a big task that splits well, such as an API, its page and its docs.

**Tests by another agent**

- **No agent grades its own work.** Turn on **Another agent writes the tests first** when you start a run. One agent writes the tests from your task and can change nothing else. Another writes the code and can't change, add or delete a test. You approve one change with both in it. It works for one agent and for a team, in the sandbox and on your own Claude plan, and it costs a second agent.
- **See what the tests prove.** Tollgate runs your checks on the new tests before there is any code. The run's page and the approval show which checks failed without the code and pass with it, and say so when the tests prove nothing.
- **When the checks fail,** the tests stay as they are and only the code is worked on again. When you send a change back, the test writer reads your notes first.
- **Your rules have a Tests section.** It says where tests are, and keeps every agent that writes code off them in every run. It can ask for a test writer every time. If your rules protect your tests today, the start form offers to let only a test writer in, as a rule change for you to approve.

**Lessons for the next run**

- **Agents start with what earlier ones learned.** An agent can leave a lesson beside its change, such as "the tests need the sample data: run the seeder first". Once you approved the change, keep the lesson, reword it or dismiss it. Every later agent on that project is told the ones you kept.
- **A new page, Lessons,** draws how one reaches the next agent, plays what happens when something goes wrong, and shows the exact words the next agent will read. Each run's page shows what its agents were told and what they left.
- **You stay in charge.** Nothing is passed on until you keep it. Lessons are advice below the task: they change no rule, no check and no approval, and agents that review a change aren't told them. A lesson with a secret, a web address or hidden characters is refused.
- **Old ones don't linger.** A later run can say that a lesson no longer holds, and you decide. A project keeps at most 20.
- **Write your own,** or have Ask AI word it.
- Your rules can turn lessons off, under **Agents and models**.

**Several projects**

- **One switcher for every page.** Pick a project at the top of the menu, and the dashboard, Runs, Proposals, Lessons, Structure, Autopilot, Rules and Metrics show only that one, until you pick another or **All projects**. The page's link keeps it, so you can bookmark a project or open two side by side. With many projects you can search the list and pin those you use most.
- **See at once which project needs you.** The switcher shows what waits for you and what runs in each project. The dashboard of all projects has a card for each, with those that need you first.
- **Each project has a page of its own:** its dashboard, with what waits for you, what runs, the projects it works with and the rules that hold there. A line says when more waits for you in another project.
- **Two letters and a color mark each project** on every run, proposal, ticket and rule set, the same for everyone in your organization.
- **The project filter on Metrics is gone,** since the switcher now narrows the whole page.

**Help on every page**

- **Ask your own Claude Code about the page you are on.** Every page starts with questions that fit it, such as **Explain this change**, **What should I check before I approve?**, **Which rules am I missing?** or **What needs me now?** Press one, paste the line in Claude Code, and the answer appears beside the page, on the Claude plan you already have. It can fill in a form for you to read and send: a task, stricter rules, or the notes to send a change back with. It can't approve, save or start anything. For now this is for someone who works alone, on the computer Tollgate runs on.
- **Copy buttons work in every browser,** also in one that keeps pages from the clipboard.

**Adding and changing projects**

- **Your own Claude Code prepares your projects.** On the Projects page, press **Add the skills**, then type `/add-to-tollgate` in Claude Code where your projects are. It reads them, finds the branch, the checks and what they need, and says which to start with. Tollgate builds the image and tries the checks in the sandbox, also on broken code to see that they notice. You follow it step by step on the Projects page, play what would happen with a good, a broken or a forbidden change, have Claude Code fix or explain what you don't like, and add it with one click, with pull requests on your code host if it is connected. For now this is for someone who works alone, on the computer Tollgate runs on.
- **Repositories that link to others can be projects now.** That means submodules, and work trees or clones that were committed by accident, which used to stop Tollgate with an error. The links stay out of the agent's copy and stay as they are in every change, and a change that touches one is stopped. The Projects page shows them before you add the project, says when they look like an accident, and has the command that takes them off the branch. Checks that need a submodule's files can't pass yet.
- **Change a project** on the Projects page: its name, branch and image. Runs already started keep the image they started with. In a team, use `tollgate:change-project`, which also sets how sensitive its code is.
- **Remove a project, and bring it back.** Its history stays.

**Integrations at a glance**

- **What is connected stands first,** apart from what isn't, with its account, the projects that use it and when it was last checked. One that stopped working comes before the rest, in red.
- **Disconnect is a button of its own.** Before anything happens, it names what stops and in which projects, and what stays.

**Reading a change**

- **What is new since the last attempt** is marked, file by file and line by line, and one click shows only that. Files that didn't change keep your tick.
- **AI reviewers' findings stand at the line they are about,** as well as in the list.

**Running agents**

- **Stop a run at any time.** Press **Stop** on its page while it is queued or at work, here or on a worker. It ends at once and can't spend any more.
- **Close the page and the run goes on.** With the default setup, a page that started a run used to load until the run was done, and closing it left the run stuck at work. Now the page opens the run at once, and you can watch it or leave. The same holds when you send a change back, start a proposal, study your projects or start a run over the API. A change you approved is delivered even if you close the page right away.
- **Agents in the sandbox reach their model on Linux** with Docker Engine, without opening the server to the network. Before an agent starts, Tollgate tries the way to the model gateway and says so if nothing answers. A firewall that keeps containers from the computer still has to let Docker's bridge in. Its parts are tested, but no agent has gone through it on a Linux computer yet.
- **A plain message when Docker isn't running,** in the quickstart, on a run and on a worker. When Docker can't start a container, the run says why in Docker's own words.
- **Claude's 5-hour limit beside the weekly one.** Set how much of each your runs may use. You are told when a limit is reached and when it has reset, with the runs that wait for you, by email, Slack or Teams. Only you see how much of your plan is used.

**Models**

- **Each model key goes only to the servers named for it.** `ANTHROPIC_API_KEY`, `OPENAI_API_KEY` and `GEMINI_API_KEY` go to their own providers, with nothing to set up. The Models page lists every key, where it goes and whether it is set, and you pick one instead of typing its name.

**Tried for real, and not yet**

- Tried with the real Claude Code on a Claude plan: preparing four real projects of one company, a team of three agents on a small made-up project, and Ask AI on a throwaway copy, where it also reported a ticket that tried to give it orders.
- An agent that writes the tests first, and lessons for the next run, have only met scripted agents.
- The way to the model gateway on Linux passes the sandbox's tests there, but no agent has gone through it on a Linux computer yet.
- Connecting GitLab, Linear, Azure DevOps and Sentry by going there is still tested against stand-ins only, and so are pull requests followed up anywhere but GitHub.
- What the earlier betas hadn't tried is still so: Codex on a ChatGPT plan, the setup helper's chat, E2B, Kata Containers and the model providers' own APIs.
- Nobody outside the project has reviewed the threat model yet, so don't rely on it in production.

**Upgrading from 1.0.0-beta.2**

Stop Tollgate and back up your database. Unpack the new release beside the old one, copy your `.env` into it, and replace its empty `storage` folder with yours. Then run `./tollgate migrate`, and `./tollgate serve`. A database can't go back to beta.2 afterwards. Then:

- **If a model route reads its key from a variable of your own,** or uses another address such as a proxy or your own models, add a line to `.env` and start Tollgate again. For example, `TOLLGATE_MODEL_KEY_HOSTS=MY_MODELS_KEY=models.example.com`. Until then its runs don't start, and the Models page shows the line to add.
- **If you work alone with Claude Code,** press **Add the skills** on the Projects page, so it can prepare your projects and answer on every page.
- **If a run from before still says it is at work** and nothing happens, press **Stop** on its page and start it again.

## 1.0.0-beta.2 (December 2026)

The second beta. Tollgate can now start work and follow it up by itself, shows where every agent is, and makes a change easier to read. A person still approves every change.

**Work that starts by itself**

- **Autopilot.** A new page with three switches for each project, all off until your rules turn them on.
    - **Retry failed checks** sends a change whose required checks failed back to its agent, told what failed, within the attempts a change gets.
    - **Start marked tickets** starts open tickets labelled `tollgate` on GitHub, GitLab, Jira or Linear, in the name of whoever switched it on, one at a time by default. Tickets from outside the team, from bots or hiding text wait for a person.
    - **Follow up on pull requests** has the agent try again when a check fails on a delivered pull request, or your team comments on its code. You approve the new change, and it goes to the same pull request as one more commit, on GitHub, GitLab, Azure DevOps and Bitbucket.
- **Autopilot with your own Claude plan.** No API key needed. Tollgate prepares the run and puts it on your dashboard, you open Claude Code with one command, and if a check fails the same terminal offers the next attempt.
- **`serve` runs the timed jobs itself,** so nothing needs cron any more: marked tickets, open pull requests, merges, audits, production signals, policy repositories and journal exports. A cron entry beside it is fine. After a computer slept, Tollgate does what it missed.

**Seeing what happens**

- **Your whole system on the dashboard.** One map of everything Tollgate connects, which of its ten steps run by themselves, which need you, and what is at each now. A second view shows every agent at once.
- **A live map of each run.** Where its agent is in the loop, what happened at every step, and the rules you set for it. Pick a step to go back to it, or play the run from its start.
- A failed check's run page shows the end of what it printed. While AI reviewers read a change, its run says so. A long task shows its first line as the title.

**Reading a change**

- **A list of files, code first,** with line numbers, the exact words that changed, and long lines that wrap. Tick each file as you read it. Characters that hide or reorder text are shown by their code.
- **A guide to each change.** An agent can explain it above the files: what happens before and now, step by step, and what gets faster or slower. Your own Claude Code can write it, or an agent your rules name. It only explains: approvals and scores ignore it.
- AI reviewers are told their name, so one called `security` or `speed` looks for that first.

**Pull requests**

- **Checks from your other systems.** A delivered run's page shows every check on its pull request, such as CI, Snyk, SonarQube or CodeQL. Rules can name the ones that must pass, and Tollgate's own check then waits for them, so your code host only has to require `tollgate`.
- **They can open ready.** If you work alone they now do. In a team they stay drafts. Rules can say either.

**Projects that belong together**

- **Say which project uses which,** on the new Projects page. A change's page then names the projects that use the changed one, and once it waits for approval one click opens the next run there with the task written.
- **Changes that merge in order.** A run started from a change in another project waits for that change: Tollgate's check on its pull request passes only once the other one is merged.
- **Suggestions for how your projects are built.** On the new Structure page, an agent reads your projects together, draws the parts of each and suggests what would make them easier to change. Use your own Claude Code, or an agent your rules name, in the sandbox. Start a suggestion as an ordinary run, or turn it down and the next study is told why. One that needs files your rules keep from agents is marked for a person.

**Connecting services**

- **GitLab, Linear, Azure DevOps and Sentry now connect like GitHub:** press Connect, allow Tollgate there and come back, with no token to copy. The first time, the page walks you through telling the service about your Tollgate. Jira, Bitbucket, PagerDuty and Datadog still take a token.
- **The Integrations page shows what works.** Each service shows whose connection it is and what it reaches. A wrong token is explained when you enter it, and Tollgate asks every service again once a day.
- **Pick a repository on any code host.** Tollgate also lists your repositories on GitLab, Azure DevOps and Bitbucket, and reads the one you pick to suggest its check and protected paths.

A button that starts something now shows a spinner until it is done, and takes no second press meanwhile.

**Tried for real, and not yet**

- Tried: a comment on a real GitHub pull request, answered with a second attempt on it; changes in two linked GitHub projects, merged in order; and guides and studies of real projects, written by Claude Code on a Claude plan.
- Connecting by going there is tested against stand-ins for GitLab, Linear, Azure DevOps and Sentry. Following up on pull requests has met a real one only on GitHub, and no real security scanner has reported a check yet.
- A structure study in the sandbox has only been answered by a stand-in for the model.
- What the first beta hadn't tried is still so: Codex on a ChatGPT plan, the setup helper's chat, E2B, Kata Containers and the model providers' own APIs.
- Nobody outside the project has reviewed the threat model yet, so don't rely on it in production.

**Upgrading from 1.0.0-beta.1**

Stop Tollgate and back up your database. Unpack the new release beside the old one, copy your `.env` into it, and replace its empty `storage` folder with yours. Then run `./tollgate migrate`, and `./tollgate serve`. A database can't go back to beta.1 afterwards. Then:

- **If you connected GitHub,** allow your app to read Checks and Actions in its settings on GitHub, so Tollgate can see what failed.
- **If you connected Bitbucket,** connect it again to give its workspace.
- **If you chose your notifications,** tick "A run waits for your Claude Code" to hear about it.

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
