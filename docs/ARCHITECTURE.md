# Architecture

Tollgate has three parts: a **control plane** where people set rules and approve changes, **workers** that run agents in sandboxes, and a dependency-free **trust core** that both use to decide what is acceptable.

```mermaid
flowchart TB
    subgraph People
        CE[Chief engineer]
        ENG[Engineers]
    end
    subgraph Tools
        TRK[Jira, GitHub Issues, GitLab, Linear, a system of one's own]
        HOST[GitHub, GitLab, Azure DevOps, Bitbucket]
        CI[CLI, CI, other services]
    end
    subgraph ControlPlane[Control plane: Laravel Rust app]
        UI[Rules console and approvals, browser session only]
        API[API, bearer tokens: submit and read only]
        WF[Run workflow]
        DB[(Postgres or SQLite: rules, runs, chained events, approvals)]
    end
    subgraph Worker
        CORE[tollgate-core]
        SB1[Agent sandbox]
        SB2[Verification sandbox, no network]
        PX[Relay to the model gateway]
    end
    CE --> UI
    ENG --> UI
    CI --> API
    TRK --> WF
    UI --> WF
    API --> WF
    WF --> DB
    WF --> CORE
    CORE --> SB1
    CORE --> SB2
    SB1 --> PX
    PX --> API
    API --> MP[Model provider]
    WF --> HOST
```

## Components

| Component | Where | Responsibility |
| --- | --- | --- |
| Trust core | `crates/tollgate-core` | Paths and patterns, scope rules, manifests and diffs, scope checks, candidate and approval binding, hash-chained journal, review requirements, the explainable risk score and AI reviewers' verdicts, post-merge audits of an approved patch against its branch, how far an approved patch has got in its owner's own repository, rule files read from a policy repository's commit, who pays for a model route, what the setup helper may be told and may fill in, which sign-ins to a person's own plan count and when its limits stop a run, which answers from GitHub connect it and where its app counts, the kind and task proposed from a production signal and the narrower scope it runs under, sealing, sandbox drivers (Docker; E2B, over a transport the app provides; local for development), agent adapters (headless CLIs, ACP), what the model gateway may forward, exact patches, bundles that carry trees to and from workers, and as tar archives to and from hosted sandboxes, independent verification, and what steps that show a bug say of its fix. No third-party crates. |
| Control plane | repo root (`src/`, `resources/js/`) | Organizations and roles, rule versions, projects, runs, approvals, API tokens, integrations, the run workflow, the console UI (Inertia + React) |
| Worker | The control plane's own machine (`TOLLGATE_EXECUTION=local`), or registered machines running `tollgate:worker` (`workers`), each local, private or cloud | Runs the agent or the checks for a job it is handed, in its own sandbox, and returns the agent's changes as a bundle or the checks' report (decision 0036) |
| Agent sandbox | Docker, under runc, gVisor or Kata Containers, or E2B's hosted microVMs where the rules name `e2b` (decision 0037) | Runs Claude Code, Codex, Gemini CLI or any ACP agent with only the access the rules allow |
| People | Control plane, People page and **Your sign-in**, with the trust core's `people` and `second_step` | Who belongs, with which role, who sees which project, and which ways in still count. The trust core decides whose word a change takes, who may be the second person, who holds the link and who the code, when a session or a token ends and which one-time code opens (`src/actions/people.rs`, 0095 to 0098). With single sign-on the identity provider says who belongs. Microsoft and GitHub say who someone is, the trust core's `microsoft`, `github` and `vouching` say which answers count and whom they let in, and people give the roles (`src/actions/doors.rs`, `microsoft.rs`, `github_sign_in.rs`, `arrivals.rs`, 0134, 0135) |
| Activity | Control plane, Activity page | The organization's journal and every run's in one list, as sentences: who did what, who agreed, and what it was before (`src/actions/activity.rs`, 0100). It only reads |
| Server and backups | `deploy/`, `tollgate:server-settings`, `tollgate:backup`, `tollgate:restore` | The server's image and Compose file: Caddy in front, the server and a queue without rights and without Docker, Postgres on a network of its own, and agents and checks on workers (0101). A backup is one file with the database and the delivered changes, made while Tollgate runs, without the keys, and put back only into an empty Tollgate, which then waits until someone in charge lets it go on (`src/actions/backups.rs`, `restorations.rs`, 0102) |
| Setup | `tollgate:setup`, then the console | For whoever runs Tollgate alone. A signed link, printed in the terminal and good for an hour until the first account exists, leads to a form that makes the account, the organization and its first rules. The same person then adds projects in the console: Tollgate reads a folder's committed files with Git to suggest the check, the protected paths and an image, and pins the image by digest. The trust core's `solo` decides that they are alone, and so may approve their own rules and add projects (decision 0060) |
| Prepared projects | Claude Code on the person's computer, `tollgate:suggest-projects`, then the Projects page | The `add-to-tollgate` skill has the person's own Claude Code read their repositories and write down what each needs. The control plane builds the image from the committed files, runs the checks in the sandbox on the branch as it is and again with every file an agent may change broken, and keeps the result and the step it is at. The person reads it, can play what the rules would do with a change (`resources/js/components/projects/simulation.ts`), and adds it exactly as they read it (`src/actions/project_suggestions.rs`, 0085). For one project, a press on the page starts the same: a program of its own (`tollgate:prepare-project`) has Claude Code read a copy, hands back what failed, and stops after three answers (`src/actions/preparations.rs`, 0130) |
| Teams | Control plane, with the trust core's `team` | Several agents share one task. The lead is an analyze-mode agent whose answer the trust core reads as a plan: parts with a task, exact paths and a step, none protected, none that could meet another of its step. A person starts it (`src/actions/teams.rs`). Each part is a run of its own under its team's rules narrowed to its paths, and ends when its change fits them. The trust core joins the parts of each step on the control plane's own seal, and the joined change is the team's run's: one scope check, one verification, one approval, one delivery (0088) |
| Test writer | Control plane, with the trust core's `test_writer` | A second agent writes the tests before the code is written, as the first part of a team, or of a pair no lead has to plan. The trust core works out from the rules where tests are, keeps the writer to those places and everyone else off them, and joins only what each side may write. The required checks run once on the tests alone, in a sandbox of their own, and the run's page sets that beside what they said of the whole change (0089) |
| What agents get (the harness) | Control plane, Agents page, with the trust core's `harness` and `shortening` | What the agents of a project are given, by how they start: the instruction files they read, what they may use, what keeps them in, who checks them and what came of it. The trust core says which files tell agents something and which agent reads which; `src/actions/harness.rs` reads them from the project's branch with Git and leaves nothing behind. A change that touches one is marked beside its approval (0123). A file that agents can't take in is shortened by a run that can change it and the file with its old text, and nothing else: the trust core moves that text and says whether it is still there word for word (0138) |
| Lessons | Control plane, Lessons page, with the trust core's `lesson` | What agents learned about a project, for the agents after them. The trust core reads the few short lines an agent may leave, says when they count (its change is delivered and stands) and words how later agents are told. A person who may approve the project's changes keeps, rewords, dismisses or retires each (`src/actions/lessons.rs`, 0091). They are advice: no rule, check or approval reads them |
| Security lists | Control plane, Security page and each run's page, with the trust core's `security` | Eight lists of what keeps a login, a super admin, a newsletter and more safe. The trust core has the lists and the words that lead to them, reads what an agent says of each point and works out what whoever approves has to look at. The app pins the lists on the run, tells the agent, has another one check the change, and checks whole projects as studies (`src/actions/security.rs`, `src/actions/studies.rs`, 0106) |
| Dashboard | Control plane, the console's first page | What waits for the person who opens it, by the checks that guard each thing's own page; the runs under way and what became of the others, from their journals; and what is used of their own plans and of the budgets they manage. It decides nothing (decision 0063) |
| Live road and map | Control plane, on the dashboard and each run's page | Where every run is now, from its journal, and what was turned back this week and why; beside it a map of the systems its organization connected; and for one run, a road with everyone who works on its task, and the loop made of the rules it started under. It decides nothing and shows nothing a rule or the journal didn't say, unless it says that this didn't happen. The dashboard's road is drawn in the browser with WebGL, and a run's as part of the page, with what everyone on it told the next. Both lead to the place where a person acts. The website draws a made-up task in WebGL from the same moments (`src/actions/live_map.rs`, `resources/js/components/road/`, `resources/js/components/task/`, `resources/js/site/`, decisions 0065, 0108, 0114 and 0138) |
| Projects | Control plane, Projects page | Which project uses which, as people said, drawn as a map. A change's page names the projects that use the changed one, the guide's writer is told them, and a person starts the run that follows (`src/actions/project_uses.rs`, 0074). Its change waits for the first to merge (`src/actions/change_sets.rs`, 0075) |
| Project switcher | Control plane, on every page | Which project a person narrowed the pages to, from the page's address or their session. It picks among the projects they may see and is read by no policy, rule or approval. It also counts what waits for them in each (`src/actions/project_choice.rs`, 0090) |
| Structure | Control plane, Structure page; Claude Code on a person's computer, or the sandbox | A study of how the projects are built: each one's parts, drawn as a map, and suggested changes. It only reads, is told what became of earlier suggestions, and a person starts each one as an ordinary run (0076). In the sandbox it is an analyze run under the rules of every project it reads (0077) |
| Wishes | Control plane, Wishes page, with the trust core's `wish`; Claude Code on a person's computer, or the sandbox | What someone asks for, turned into one task after another for several projects. An agent that can only read answers with a plan, which the trust core reads strictly and turns into tasks with what the person corrected. One yes starts them as ordinary runs of theirs, each once those it builds on are merged; `serve` looks every minute (`src/actions/wishes.rs`, 0136) |
| Setup guide and helper | Control plane, on every console page | The guide works out from the database how far the setup is and what comes next. The helper is a model that answers whoever sets Tollgate up, with text and at most one filled-in form, which the person reads and sends on its ordinary page. It has no tools. The trust core's `helper` decides which fields it may fill in and which values must come from the person, keeps secrets out of what it is told, and lets rules only get stricter. Its calls go straight to the route's provider, held and settled like a run's (decision 0061) |
| Ask Claude Code | Claude Code on the person's computer, `tollgate:see` and `tollgate:fill`, then the panel on every page | For whoever runs Tollgate alone. Each page has questions that fit it (`resources/js/components/helper/asks.ts`), which the person pastes in their own Claude Code. The `tollgate` skill has it read how things stand, a run, a version of the rules, proposals, lessons or the numbers (`src/actions/helper/look.rs`), and hand in one answer with at most one filled-in form. The trust core quotes what others wrote, line by line, and checks the form as it does the chat's (0086) |
| Connecting GitHub | Control plane, Integrations page | GitHub, or a company's own GitHub server, makes a private app for the organization from a manifest and hands its key to Tollgate; the person chooses the repositories there. The key waits, encrypted, until GitHub itself says where the app is installed, then becomes one of the organization's GitHub App integrations. The trust core's `connect` decides which answers count (decisions 0062, 0116) |
| Connecting other services | Control plane, Integrations page | The person allows Tollgate there and comes back (`src/integrations/sign_in.rs`), and access is renewed as it runs out. Each server has a page of its own to send them back to, and the trust core's `connect` counts an answer only there. Meanwhile the sign-in waits in the cache, encrypted (`src/actions/unfinished.rs`). Jira and Datadog take Tollgate in by themselves at each press. Sentry knows it, and so do GitLab, on a person's own computer, and Linear, at the usual address there. Azure DevOps and PagerDuty have to be told about it once, and GitLab and Linear about a Tollgate that is elsewhere. If what the person allowed reaches several Jira sites, Sentry organizations or Bitbucket workspaces, or another one than is connected, they say which one is meant before anything changes (`src/http/handlers/integration_sign_in_choices.rs`). A signed-in Jira is asked through Atlassian's server for AI tools (`src/integrations/jira.rs`, `src/integrations/mcp.rs`). Bitbucket lets in only an app with a secret: the sign-in server keeps one, and whoever runs Tollgate as a server registers their own (`src/integrations/secret_app.rs`). A token works for all of them. Each connection is tried before it is kept and asked again daily (`src/integrations/reach.rs`, decisions 0069, 0116 to 0119 and 0121) |
| Open tickets | Control plane, **Start a run** and the Wishes page | Which trackers an organization has or could connect, and what is open there, asked each time and kept nowhere (`src/integrations/open_tickets.rs`). Who sees which Jira projects and Linear teams is decided in `src/actions/trackers.rs` (decision 0137). A form that was left to connect a tracker waits in the browser's tab (`resources/js/components/task/comingBack.ts`) |
| A system of one's own | Control plane, Integrations page and **Start a run**, with the trust core's `tracker` | A CRM or tracker that a company built, asked through its API, where a file describes that (`src/integrations/open_api.rs`, decision 0129), or through the server it keeps for AI tools. The trust core picks which requests may be sent or tools called, by what they are called and take, and only if they fetch something or say that they only read. The app looks for the tasks in their answers (`src/integrations/own_system.rs`), lists the open ones for whoever may start runs, and a task goes to an agent like any ticket. The system says itself where people sign in, which counts only on its own server (`connect::is_on`, decision 0127). The settings of a Tollgate can give it a name, its address and a logo (`own_system::known`, `resources/js/components/integrations/known.ts`, decision 0128) |
| Sign-in server | Cloudflare Workers, one for everyone who uses Tollgate on their own computer | Keeps the secrets of Tollgate's apps at Bitbucket and Slack, and adds them when someone signs in there or a sign-in is renewed. It sends people back only to their own computer, stores nothing and sees no code. One file, `sign-in-server/worker.js` (decisions 0118 and 0122) |
| Several accounts | Control plane, `src/integrations/accounts.rs` | A code host can be connected once for each account. Each project, and the repository the rules are read from, names the one it goes through (`integration_id`), and nothing falls back to another. The trust core's `connect::carries` is asked at every use (decision 0093) |
| While the checks run | Control plane, on a run's page, the dashboard and in the terminal | Which required check runs, how long each took, and about how long is left, by what each took in the project's last runs. The program that runs them keeps it in the cache, at least every ten seconds, so a page also knows when nothing is heard any more. For display only: the report decides (decision 0110) |
| Before and after | Control plane, on a run's page and in the terminal, with the trust core's `proof` | For a bug fix done on a person's own Claude plan. Another Claude Code of theirs writes steps that show the bug, from the task and the old code alone. The trust core runs them on a fresh copy of the old code and, if the bug shows, on one with the change, in the sandbox of the checks. It reads how they ended and what they printed, and keeps "gone", "still there" and "can't tell" apart. A program of its own makes the proof, so it goes on without the terminal, and ends once the run is decided. It counts for nothing in the approval (`src/actions/proofs.rs`, `resources/js/components/proof/`, 0113) |
| After the approval | Control plane, on the page of a run whose project is a folder on this computer | How far the approved change is there (on a branch, committed, pushed, merged) and the next step for whoever asked for the run. The trust core's `folder` reads the repository with Git, offline and without starting anything it names, and recognizes the change by what it does to the files, committed, staged or neither. It is looked up while the page is open, kept nowhere and decides nothing (`src/actions/take_home.rs`, `resources/js/components/takeHome/`, 0109). `tollgate:take-home` runs the same steps in their terminal, each after they said yes, with their Git and their sign-in (`src/console/take_home.rs`, 0111) |
| Own computer | `tollgate:claude` and a run's page, where a person runs Tollgate on their own computer and the rules allow it | Lays a run's sealed source out for whoever started it, starts their own Claude Code there. With no run waiting, the command asks for the project and the task and starts one, by the same checks as the New run page (0094). The button on the page is for whoever has the only account. It starts a program of its own, which has Claude Code work with nobody beside it, reading and editing files and running nothing, hands it the project's instructions from the sealed source (0124), tells the page what it does, and goes on after failed checks (`src/actions/claude_sessions.rs`, `src/actions/unattended.rs`, `src/support/stream.rs`, `src/support/programs.rs`, `resources/js/components/ownComputer/`, 0115). Stops Claude Code at the share of their five hours or week they set, tells them when a limit is reached or has reset (0083), and takes the change back, checked like a worker's. For a run in analyze mode it can only read, and what it says last is the report (0131). No sandbox, no gateway, and none of Tollgate's secrets (decision 0059) |
| Verification sandbox | Same drivers, always without network | Reruns the base branch's checks on the patched sealed tree |
| Services | Docker, beside the verification sandbox, and beside the agent where the rules allow | Databases and caches the rules declare, from images pinned by digest, each verification's own: an internal network that reaches nothing else, a password made for the run, everything removed after. Other drivers refuse a run that needs them (decision 0053) |
| Notifications | Control plane | Tells the people who can act when a change or a rule version waits for approval, a proposal waits to be started, a prepared run waits for its person's own computer, or a run fails or is blocked: by email, in Slack and Teams through incoming webhooks, and through signed outbound webhooks. A channel at Slack is chosen there, or its address is pasted (`src/actions/slack_connection.rs`, 0118). Each person picks events per channel; chief engineers share channels with an organization or a team. Messages are queued with retries and carry no patch, task or hidden text (decision 0052) |
| Scorecards | Control plane, on the metrics page | For each agent on each model route, overall and by project: what became of its build runs, how often a person approved a first attempt, what audits found of what it delivered, cost per kept change and time to delivery. Each run counts once, under the agent and route it ran with. Each challenger is set beside the usual route, over the runs whose rules named it. Scorecards only report: routing and rules never read them (decisions 0054, 0057) |
| Policy repository | Control plane, with the trust core's `policy` reader | Where an organization keeps its rules in Git: the linked branch's tip, fetched shallowly every five minutes, and one rule file per rule set in one folder there. A changed file becomes a draft rule version, which changes nothing until a chief engineer proposes it and a second admin approves it in the console (or the same person, alone in the organization). Pull requests are never read (decision 0055) |
| Exports | Control plane, every minute | Sends each organization's record to the SIEMs and buckets a chief engineer names: every run's journal events with their hashes, each signed evidence envelope, and the organization's own chained journal of rule approvals, exports and retention changes. In order, at least once, keyed by hash, signed, and locked for the retention period where a bucket supports it; a destination that fails backs off and never holds up a run (decision 0056) |
| Model gateway | Control plane | Lets the agent reach only its routed model, with a per-run token in place of the provider key, and refuses tools that run at the provider (the trust core's `gateway` decides); meters and logs every request. On a route people's own ChatGPT plans pay for, it adds the sign-in of whoever started the run, only for OpenAI's own address, and counts tokens instead of cents (0058). Speaks Anthropic's, OpenAI's and Google's APIs. Each provider key goes only to the servers named for it on the server Tollgate runs on, which the trust core's `model_key` checks before every call (0084). A relay on the run's own Docker network is the agent's only way to it, and with Docker Engine on Linux the relay goes through a listener on the bridge that takes connections from it alone (0081); in E2B, the gateway's public addresses are the only ones the sandbox may reach (decisions 0014, 0025, 0037) |

## Run lifecycle

| Step | What happens | Recorded in the journal |
| --- | --- | --- |
| Admit | A ticket arrives from a tracker, the console or the API. Hidden text is flagged. | Ticket source, requester |
| Start by itself (optional) | Where the rules let marked tickets start and someone who may start runs switched it on for the project, `serve` lists the tracker's open tickets with the label every minute. The trust core starts only ones the team wrote, with nothing hidden, a few at a time, each once, in that person's name; the others wait for a person. With the agent on a person's own computer, the run is prepared and waits for that person to open it (`automatic`, 0066, 0068) | Why it started by itself |
| Propose (optional) | Hourly, Tollgate reads the errors a project's Sentry project resolved, the incidents its PagerDuty service resolved and its Datadog monitors that fired and recovered, where its rules give that kind of proposal paths. Which ones are the project's own, a person says on its page, out of what the service lists and lets Tollgate read (`src/integrations/signals.rs`, decision 0120). The trust core decides the kind (a regression test for an error, an alert for an incident a person reported, a runbook for one monitoring raised or a monitor that fired) and drafts the task from a few capped fields. A person reads it and starts the run, unless the rules leave it nowhere to write: then the core says why, and the page leads to the rules in the way (`src/actions/proposal_rules.rs`) | Signal reference, kind, task digest, hidden text, who started it |
| Follow up (optional) | Two weeks after a proposal's change merges, Tollgate asks once, where the signal came from, whether it came back: the error seen again, another incident a person reported on the service, or the same incident or monitor firing again, with how long a recurring incident took to resolve. The metrics page counts that by kind | Outcome, when it came back, resolve times |
| Resolve rules | Org, team and repo rule versions combine; lower levels can only tighten. A proposed run's writable paths narrow to the ones every level gives its kind | Rule version ids and fingerprint |
| Seal | The base commit is exported; selected uncommitted changes applied; manifest and tree hash recorded. Links to other repositories are left out and named, and no change may touch them (0087) | Base commit, tree hash, links left out |
| Route and reserve | Cheapest model route allowed for the repo's data class; budget reserved atomically. A build run whose rules name a challenger draws for it from its first attempt's ID and the rule fingerprint, and takes the challenger's agent and route only if every level allows them (decision 0057) | Route, rejected routes and why, reservation, the challenger draw |
| Execute | Agent runs in the sandbox. Protected paths mounted read-only, egress closed except the model proxy, timeout enforced. For Claude Code on a person's own computer, the run waits up to seven days for them to hand a change over from a terminal (decision 0059) or to start it from the run's page (0115). | Agent and image digest, duration, usage; who started Claude Code from the page and what they added, and why it stopped |
| Share the task (optional) | For a team, Execute has three steps. The lead runs with every file read-only and its plan waits for a person, unless they asked for it to start at once. The parts of a step run at the same time, each on a copy of the sealed tree with the earlier steps' changes, and are checked against their own paths. Each step's parts are joined before the next begins. A part that fails stops the others. An attempt after a team's is one agent's, which starts from the joined change (0088). With a test writer, its part goes first, and while the code is written the required checks run on the tests alone. After failed checks the tests are kept and only the code is worked on again (0089) | The plan's hash, who started it and whether they changed it, each part's patch hash, the joined tree |
| Scope check | Manifest diff of sealed tree vs work tree, checked against the rules | Changed paths, violations |
| Verify | Patch applied to a fresh copy of the sealed tree; the services the rules declare start on a network of their own; required checks run in a new sandbox whose only network is theirs. After a hand-over from a terminal this goes on in a program of its own, and a Mac is kept awake meanwhile (decision 0110). | Report hash, per-check results, services and their images |
| Retry (optional) | Where the rules say so, a change whose required checks failed gets its next attempt from the same sealed commit, for the same person, told the cleaned end of what each failed check printed, within the attempts a change gets. A change the gate refused, or the same change handed in again, is not retried (`automatic`, 0066) | The next attempt, or why none started; the hash of what it was told |
| Review | Each AI reviewer the rules name reads the verified change in its own sandbox, on a fresh copy of the tree; the trust core reads its findings, which can only add points and requirements | Each verdict's hash, findings, answer hash |
| Security check | If the change is about a security list and the rules name an agent for it, that agent goes through each point in its own sandbox, after the reviewers. What it leaves open, or no answer, adds points and approvals. A person can ask their own Claude Code instead, which adds none (0106) | The check's hash, the open points, or why there is none |
| Guide | If the rules name an agent for it, or a person asks their own Claude Code, it explains the verified change as a flow before and now and its effect on speed; nothing depends on it (0072) | Its writer and the answer's hash |
| Before and after (optional) | For a bug fix on a person's own Claude plan, as soon as there is a change: steps that show the bug run on the old code and on the new. Nothing depends on it (0113) | Its writer, the hash of the steps and of the whole proof, how the steps ended on each, and what that means |
| Approve | Humans tick each security point that is still open and type the confirmation code for the candidate hash, until distinct approvers meet every requirement of the review rules and the change's risk score | Approvers, the open security points they looked at, candidate hash, risk score and requirements |
| Deliver | Candidate and approvals recomputed from stored artifacts; must match and still meet the review rules; PR or MR opened, ready or as a draft (0073) | PR link, commit |
| Take home (a folder) | For a project in a folder, delivery ends with the patch written. Its owner puts it on a branch, commits, pushes and merges it, one step at a time, with the run's page looking how far it is (0109) or with `tollgate:take-home` beside them (0111) | Nothing: the folder is its owner's |
| Settle | Actual spend recorded; evidence statement signed | Spend, evidence digest |
| Pass on lessons (optional) | What the run's agents learned waits for a person who may approve the project's changes. The next run is told the kept ones below its task, unless its rules turn that off (0091) | Each lesson's hash, or why it was refused; which ones a run was told, and the hash of their text |
| Merge | The code host merges or closes the request; a scheduled check asks it which | Merge time, head commit, whether it was the delivered one |
| Follow up on the request (optional) | Where the rules say so, every five minutes Tollgate reads the checks that failed on a delivered request and the comments on its code. The trust core decides whether the next attempt starts and which comments it is told; that attempt goes through the same steps, and its delivery is one more commit on the same request (`automatic`, 0070) | Which checks and comments, the next attempt, or why none; the commit that updated the request |
| Audit | Two weeks after the merge, the trust core reads the approved patch against the merged branch, file by file: kept, reworked or reverted. The metrics page sets that against the change's risk for the chief engineer; audits change no rule | Fate, files not kept, commit read |

## Running an agent

Agents run inside the sandbox in one of two ways (`crates/tollgate-core/src/agent/`, DECISIONS.md, 0008):

| Kind | How it runs | What comes back |
| --- | --- | --- |
| Headless CLI: Claude Code, Codex CLI, Gemini CLI | A fixed command line, the task on stdin, then the CLI runs until it exits | Final message, error and token usage from the CLI's JSON output |
| Any ACP agent | JSON-RPC 2.0 over the agent's stdin and stdout: `initialize`, `session/new`, the routed model through `session/set_config_option` if the agent offers it, one `session/prompt`. Permission requests are granted once; file-system and terminal requests are refused, because they would run on the host | The agent's message chunks; no token usage |

Each agent holds one secret, the routed model's key. What an agent reports about itself is its own claim; the scope check and verification decide whether its change is acceptable.

## Workers

With `TOLLGATE_EXECUTION=workers`, the control plane runs no agent and no check itself. The run's agent and its checks each become a job, and registered workers pull them over HTTPS with their own tokens (`src/workers/`, decision 0036):

```mermaid
sequenceDiagram
    participant CP as Control plane
    participant A as Worker A
    participant B as Worker B
    CP->>CP: seal, queue the agent job
    A->>CP: claim (its sandbox)
    CP-->>A: agent job, gateway token
    A->>CP: download the seal (bundle)
    A->>A: run the agent
    A->>CP: still mine? (every 3 seconds, and a "no" kills the sandbox)
    A->>CP: changes (bundle)
    CP->>CP: rebuild on its own seal, scope check, patch, queue the checks job
    B->>CP: claim
    CP-->>B: checks job, patch
    B->>CP: download the seal
    B->>B: run the checks, offline
    B->>CP: report
    CP->>CP: report must answer the required checks; queue the review job if the rules name reviewers
    B->>CP: claim
    CP-->>B: review job, patch, a gateway token per reviewer
    B->>B: run each reviewer on the patched tree
    B->>CP: each reviewer's answer
    CP->>CP: the trust core reads each answer; candidate; wait for approval
```

For a team, the lead and each part is an agent job of its own. A worker that ran any of them, in this attempt or in one the change goes on from, never gets the checks or the reviews, and while a team's agents are handed out one worker that could still take the checks is kept free (0088). Trying a test writer's tests without the code is a job like the checks, held to the same limits; if nobody takes it in time, the run goes on without it (0089).

A worker is handed a job only for its own organization, for code no more sensitive than its limit, in a sandbox the run's rules accept, and never the checks or the reviewers of a run whose agent it ran. A reviewer the worker didn't run, or ran in another sandbox than it said, gives no verdict. A job nobody finishes in time stops its run and closes its gateway.

## Trust boundaries

1. **Agents are untrusted.** Everything they produce is data until scope check, verification and a human approval say otherwise. They never hold push, deploy or long-lived credentials.
2. **Repository content is untrusted.** Tickets, issues, PR titles, comments, `AGENTS.md` and config files can carry injected instructions. Rules come from the org console and the base branch only, never from the candidate branch.
3. **API tokens are not people.** Tokens can submit runs and read status. Approvals, rule changes and integration secrets require a browser session with a human role.
4. **Workers are trusted to run sandboxes, not to say what happened.** A worker sees the code it is sent and holds the run's gateway token while its agent runs. Everything it sends back is checked by the control plane: changes are rebuilt on the control plane's own seal and scope-checked, and a report counts only for the run's required checks, the exact seal and patch, and the sandbox the worker claimed. The checks and the reviewers run on another worker than the agent.
5. **A hosted sandbox sees the code.** E2B is trusted like a worker to run what it is asked, with the network it is given, and is sent the code, the ticket and the run's gateway token. Rules must name it, and what it sends back is checked as a worker's is.
6. **A person's own computer is not a sandbox.** Where the rules allow it, whoever started a run may run its agent there as themselves, so what protects that computer is what they let Claude Code do. The change they hand over is worth no more than a worker's: rebuilt on the seal, scope-checked, verified in a sandbox and approved. A report they hand over is held to the seal too: if any file changed, the run is refused.
7. **The control plane is a high-value target.** It holds repo access and model keys for a whole company, so integration tokens are encrypted at rest and every step of a run is in its chained journal.
8. **One person is never two.** What takes a second person, such as rules, someone new with a say, or where a model gets code, stays that way however the first one goes about it: who asked never holds both halves of what lets the other in.

## Candidate hash

Approval is bound to a single hash over:

- base commit
- sealed tree hash
- patch digest
- verification report hash
- rule fingerprint
- agent identity
- requester
- the AI reviewers' verdicts, where the rules name reviewers
- for a change sent back, the attempt's number, its notes and the candidate it answers

See `crates/tollgate-core/src/candidate.rs`. Approval and delivery rebuild the candidate from stored artifacts, every sealed file included, and refuse if the hash changed. The run's page rebuilds it from the list of the sealed files, which counts only while it has the recorded tree hash (0104).

How many people must approve, and who, is not in the hash: it is worked out by `crates/tollgate-core/src/review.rs` from the run's rule versions and the verified change, at approval and again at delivery ([DECISIONS.md](DECISIONS.md), 0038). The reviewers' verdicts are in it, so an answer changed after anyone saw it blocks the run (0039).

## Laravel Rust notes

The app uses Laravel Rust 0.x (public beta, Rust 1.99+). Before writing app code, read the version-matched docs as described in `AGENTS.md`. APIs this design relies on, all confirmed in the framework docs:

- Durable workflows: `run.step(...)`, `run.wait_for(token)` and `workflow::resume`
- Blocking work: `task::spawn_blocking`
- Stateless auth: `RequestGuard` for API tokens
- Secrets on models: `Encrypted<String>`
- Authorization: `#[policy]`
- Timed work inside `serve`: ticks (`with_ticks`) look for marked tickets and start `schedule:run` once a minute, and every scheduled job runs `on_one_runner` through the database cache (0066, 0067)
