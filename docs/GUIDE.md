# Guide

How to use Tollgate, from your first project to a whole company. The [README](../README.md) installs it, and [SERVER.md](SERVER.md) puts it on a server for a team. [DECISIONS.md](DECISIONS.md) says why it works the way it does.

| You want to | Read |
| --- | --- |
| Add your projects and start | [Your first project](#your-first-project) |
| Know what you see | [Find your way around](#find-your-way-around) |
| Turn a client's wish into tasks | [From a wish to tasks](#from-a-wish-to-tasks) |
| Get more out of an agent | [Runs](#runs) |
| Decide about a change | [Before you approve](#before-you-approve) |
| Bring an approved change to its merge | [After you approve](#after-you-approve) |
| Say what agents may do | [Rules](#rules) |
| Let work start by itself | [Autopilot](#autopilot) |
| Connect GitHub, Sentry, Slack and more | [Your other systems](#your-other-systems) |
| Use a stronger sandbox, or more machines | [Where agents run](#where-agents-run) |
| See whether agents do well | [Look back](#look-back) |
| Work on projects that use each other | [Several projects](#several-projects) |
| Bring in other people | [People](#people) |

## Your first project

On the **Projects** page, name a folder on your computer. Tollgate reads what is committed there and suggests the command every change must pass, the paths no agent may change, such as your tests, and a Docker image, which it pins by digest.

For a repository on GitHub, GitLab, Azure DevOps or Bitbucket, connect it on the **Integrations** page first. Then pick it from the list, and Tollgate reads it the same way.

The dashboard shows how far you are and has one button for the next step, until you approve your first change. If you have Claude Code on your computer, you don't have to know what to fill in: [press **Let Claude fill this in**](#let-your-claude-code-prepare-your-projects).

### Checks run without internet

So the image must already have the packages your tests need. The page gives you a command that builds one. For a Node project it looks like this:

```sh
docker build -t my-app-checks -f - ~/code/my-app <<'IMAGE'
FROM node:24-bookworm-slim
WORKDIR /
COPY package*.json ./
RUN npm ci
IMAGE
```

Then name `my-app-checks` as the image. Tollgate copies your source to `/work`, and Node finds the packages in the folder above it. If your checks need a database, [your rules can start one](#databases-for-checks).

### Let your Claude Code prepare your projects

This is for someone who works alone, on the computer Tollgate runs on, with [Claude Code allowed in the rules](#work-with-your-claude-plan).

**One project.** Press **Add a project**, say where it is, and press **Look inside**. Then press **Let Claude fill this in**. Your own Claude Code reads a copy of what is committed and answers, and Tollgate tries the answer. If something fails, Claude Code gets back what was printed, and answers up to three times. The **Projects** page shows it live, with **Stop** beside it, and you can close the page meanwhile. It takes from a few minutes to an hour, depending on how long your checks take.

**Several at once.** On the **Projects** page, press **Add the skills**. Then open Claude Code in the folder that holds your projects, and type the line below. There it also finds out how the projects use each other, and asks you at most three questions.

```text
/add-to-tollgate
```

Either way:

- **It reads** the project and its CI: which branch changes go to, which checks are quick and catch mistakes, which packages and services those need, and what a merge sets off. It changes nothing in your projects and never opens secrets.
- **Tollgate tries it.** It builds the images and runs the checks in its sandbox, so you learn now, and not on the first run, whether they work. It also breaks every file an agent may change and runs the checks again. If none of them notices, the project can't be added yet.
- **You see what would happen.** Each project waits on the page with its commands, its paths, its image and what to watch out for. Press **See what would happen** to watch, on a small map, what Tollgate would do with a good change, a broken one, or one to a protected file. If a check fails, **Let Claude fix it** sends Claude Code back to it. Under **Ask your Claude Code** are ready words for your terminal, to have it explain or change something.
- **You add it.** Nothing is added before you press **Add this project**.

If your clone comes from a code host you connected, approved changes arrive there as pull or merge requests. Otherwise they stay on your computer.

A project may link to other repositories, as submodules for example. Those links stay out of the agent's copy and as they are in every change, and the project's card names them. A check that needs a submodule's files can't pass yet.

### Work with your Claude plan

With a Claude plan and Tollgate on your own computer, your own Claude Code does the work, signed in as you. You need no API key. Choose **Claude Code on your computer** when you start a run. If it isn't among the agents, allow it in the rules first, under **Agents and models**. Then it works by itself, or with you in a terminal.

**By itself**. Choose **It works by itself** when you start the run, or press **Start Claude Code** on the run's page:

1. Tollgate starts your own Claude Code in a copy of the source, with the task, anything you add to it, and [what the project tells its agents](#see-what-an-agent-gets).
2. The page shows what it reads, what it changes and what it says. You can close the page. **Stop** ends it and keeps what it did, and **Go on** starts it again from there.
3. When it is done, Tollgate holds the change to the rules and runs the checks in the sandbox. Where your rules retry failed checks, it goes on by itself, told what failed.
4. You read the change, with Claude Code's closing words above it. Then you approve it, or send it back with notes, and it goes on with those.

**Only to look at something**. Choose the mode **Analyze**, and Claude Code reads the code by itself and changes nothing. It gets tools to read and search, and none to change a file or run a command. What it says last is the report, and it comes to the run's page. There is nothing to approve. It reads code only: it doesn't open your website or use your app. From the report you [start the run that fixes what it found](#start-one-from-a-report).

Nobody sits beside it to allow anything, so it can read and edit files in its copy and can run no command at all. If it stops before it is done, the page says why, such as a question it has, a plan with nothing left, or a file your rules keep from it. Answer it there, or give it a hint, and let it go on. This button is there when you are the only one with an account on your Tollgate.

**With you, in a terminal.** Choose **You work with it**, and paste the command from the run's page:

```sh
./tollgate tollgate:claude
```

1. It opens your own Claude Code in a copy of the source, with the task. Claude Code first asks whether you trust that folder.
2. When the work is done, leave with `/exit` and hand the change over. Tollgate holds it to the rules and runs the checks in the sandbox.
3. If a check fails, the same terminal offers the next attempt, told what failed.
4. Leave the terminal open, and once you approved in the browser, it [takes the change home](#a-project-in-a-folder) with you.

Good to know:

- **You can begin in the terminal.** If no run waits for you, the command asks which project and what to do. Type the task and press Enter, or paste one of many lines. Where several people have an account, add `--as` and your email address.
- **You can change your mind**. Open a run in a terminal that worked by itself so far, or press **Go on** on the page of one you had open in a terminal. It finds what was done before, and what you added to the task on the page. The terminal also shows what Claude Code said last.
- **You can close the terminal.** Before the hand-over your work is kept, and the same command offers to go on with it. After the hand-over the checks go on by themselves. The run's page says which one runs and about how long is left.
- **Your Mac stays awake** while an agent or checks are at work, as long as its lid is open. `TOLLGATE_STAY_AWAKE=false` turns this off. On battery you are told to plug it in.
- **You set the limit.** On **Your accounts**, say how much of your plan it may reach in each 5 hours and in each week, such as 80%. Claude Code reports both as it works, and stops there. You alone are told when a limit is reached and when it has reset.

Tollgate never reads your sign-in, and starts Claude Code only when you told it to. A marked ticket waits until you have read it. This agent runs outside Tollgate's sandbox. So in a terminal, read what Claude Code asks before you allow it, and use an agent in a sandbox for tickets from people you don't trust.

### Work with your ChatGPT plan

Codex can use your ChatGPT plan instead of an API key. On **Your accounts**, sign in at OpenAI, then add the route the page offers. Only the runs you start use your plan. The agent never sees your sign-in: the gateway adds it to each request it has checked and sends it only to OpenAI. You choose how many tokens Tollgate may use in a week, and the page shows the last seven days against that limit. If Tollgate runs on another machine, the page explains how to finish the sign-in from yours.

OpenAI calls this a preview and decides which plans other apps may use. When we tried a free account, it was refused. So far only the sign-in has met the real OpenAI.

## Find your way around

### The live road

The **dashboard** opens on a road. Each project is a garage, each run is a truck, and the gate at the bridge is you. Trucks drive when their run goes on: from the garage to a sandbox, under the arch of your rules, through the checks to your gate, and over the bridge to your code host. Press anything to see more and to act:

| Press | You see | You can |
| --- | --- | --- |
| The gate | Everything that waits for you | Open each one, to review, read or start it |
| A truck | Where the run is, how long that has taken and how long it usually takes | Review it, watch it work, or ask the AI about it |
| Turned back | What a rule, a check or a person stopped this week, and why | Try the task again, with the reason in front of you |
| A code host | The pull requests that went out, and which were merged | Open them there |
| A garage | A project's runs | Start one there, or see only that project |

After a while away, it says what happened since you last looked. A change is listed as yours only if you may approve it now, and you approve on its own page, never on the road. Below the road are what the last two weeks' runs ended with, and how much of your plan and of the month's budget is used. The road stays still for people who asked their computer for less motion, and a browser that can't draw it shows a flat map.

**How it works**, beside the road, is a map of everything Tollgate connects, from where the work comes in to the look back after a merge. It says which steps run by themselves, which need a person, which aren't connected yet, and what is at each now.

### One project or all

The **project switcher** at the top of the menu narrows every page to one project, and the choice stays from page to page. Beside each project it shows how much waits for you there and how much is under way. *All projects* gives each a card on the dashboard, those that need you first. Every run, proposal, ticket and rule set carries its project's mark, two letters and a color.

### A run's page

It draws the task as a road with everyone who works on it, in the order they work: the planner, whoever writes the tests, the coders, Tollgate with your checks, the agents that look for mistakes, and you. A run with one agent shows fewer. A truck carries the work from one to the next. Who is at work is blue, who is done is light blue, where something was turned back is red, and yellow waits for you. The page refreshes itself while the run is in progress.

- **What they told each other** stands beside the road, the newest first: your task, the plan, what each agent said about its work, what Tollgate's checks came to, what was found and what you sent back. An agent's words are its own. What really changed is further down, as Tollgate rebuilt and checked it.
- **Press anyone on the road** to see what they got, which files they may change, what they handed over and what they never see.
- **Pick any step** to go back to it, or press **Play from the start** to watch the run again.
- **See how it will go** plays the rest of a run that is still under way.
- **What if** plays what this run's rules would do: an agent changes a protected file, the code is wrong, you send it back, or a line changes after your yes. The page says all the while that this didn't happen.

Press **Tollgate** on the road to see what the run's rules set, such as the paths an agent never touches, the checks it must pass, who approves it and how many attempts it gets. You approve further down, beside the exact change, never on the road.

### Ask AI on any page

Every page starts with questions that fit it: **What needs me now?** on the dashboard, **Explain this change** and **What should I check before I approve?** on a change that waits for you, **Which rules am I missing?** on your rules. Press one, or press **Ask AI** and use your own words. The answer stands beside the page. If it calls for a form, such as stricter rules or notes to send a change back with, the form is filled in, and you read it and send it.

Two can answer:

- **Your own Claude Code, on the plan you have.** Press **Add the skills** once. After that, a question becomes a line to paste in Claude Code, such as `/tollgate Explain the change in run 6`. You can also type `/tollgate` there without opening a page. It works for someone alone, on the computer Tollgate runs on, and reads a project's code only where the rules allow it.
- **The chat in the panel,** with your ChatGPT plan or an API key. It knows how Tollgate is set up, never your code, and helps you set it up, such as "connect my GitHub" or "always run my tests". A Claude plan doesn't work here: Anthropic doesn't let other products use one.

Either way:

- **It changes nothing itself.** It can't save a form, approve a change, put rules in force or start a run, and it can only suggest stricter rules.
- **It never needs a token.** Paste tokens into their own form. A message or an answer that looks like it has one is refused.
- **What a ticket or an agent wrote is marked as such** before Claude Code reads it. In a try, a ticket told the AI to call the change safe and have it approved, and Claude Code told the owner about that instead. Still, read the change yourself: an AI can miss things.

## From a wish to tasks

A run is one change to one project. What a client or a colleague asks for is often more: a few sentences that touch several projects and leave questions open. Write that down on the **Wishes** page. An agent reads your projects and plans a task for each one that has to change. You correct the plan and say yes, and the tasks start in the right order.

**When to use which:** if you know the one project and what should change in it, [start a run](#start-one). If you only know what should be possible afterwards, write a wish.

### Write a wish

1. Press **New wish** and choose where it comes from. **Write it myself**, or press a tracker, such as GitHub or Jira, and then [one of its open tickets](#pick-a-ticket). That fills in what the ticket says.
2. Say what should be possible afterwards, in your own words or your client's. How it is built is not your part. Change what the ticket said as you like.
3. **Attach the files it speaks of**, such as a design or a list. Text, pictures and PDFs can be read. Save a Word or Excel file as a PDF first. If your words speak of a file and none is there, the page asks for it before anyone reads, because an agent without it has to guess.
4. Tick the projects to read. The agent finds out which of them have to change, so leave one in if you aren't sure.
5. Press **Read my projects**. On your own computer your own Claude Code reads them, on [your Claude plan](#work-with-your-claude-plan). On a server it is the agent your rules name for [studies](#have-an-agent-study-how-they-are-built), in the sandbox. It can change nothing. You can close the page, and **Stop** ends it.

A good wish says who wants to do what, and how you would notice that it works. It also says what must stay as it is. **Try an example** plays the whole way with a made-up shop.

What you typed stays in this tab until you send it, also when you look at another page or load it again. Files have to be attached again.

### Pick a ticket

Wishes and runs begin the same way: with a button for each tracker that Tollgate can read.

- **A tracker that is connected** shows its open tickets, the last changed first, with who has them and which already have a run. Press one. The field above the list looks through it, and a number typed there, such as `ENG-12`, loads any other ticket.
- **One that isn't** says **Connect**. Allow Tollgate there, and you are back where you were. If someone else connects services in your company, the page says so.
- **If you have written something already,** Tollgate asks whether to add the ticket's words to yours or to replace them.
- **If a ticket hides text that a reader wouldn't see,** the page shows it. An agent never gets it.

**In Jira and Linear you may not see every ticket.** Tollgate sees there what the person who connected it sees, which can be more than everyone here should. So whoever may connect services sees all that is open. Everyone else sees the Jira projects and Linear teams that work here has already come from, and loads any other ticket by its number.

### Correct the plan

The agent plans the smallest version that is really useful. Whatever else the wish asks for stands under **Left for later**. Read the plan like the work of a new colleague: in our trials it chose the right projects for four wishes of five and said nothing wrong about the code, but it left out about a third of what had been needed in the end.

| You see | You can |
| --- | --- |
| **Only you can answer these** | Choose another answer, or write your own. The agent's choice is marked, and the plan was made with it |
| **The tasks, in order** | Take one out with its tick. What waited for it then waits for what came before it |
| **Left for later** | Take a piece in with one press. It becomes a task of its own, after the others |
| **What is wrong or missing?** | Write a note. It goes to the agent of every task |
| **A person has to do this** | Remember it: no agent does these |

None of that needs the agent again, and the road above shows at once what would start. If the tasks should be cut differently, write that down. If a file or a ticket was missing, attach the file or press **Add a ticket**. Then press **Plan again with this**. If no better plan comes, the one before is still there, with your corrections. If someone else had it planned again while you were reading, your yes is refused and the page shows the new plan, so you never start what you haven't seen.

**A wish is too big** if a task reads like several, or if you can't say how you would try it out. Then ask in the note for a smaller first version, or take tasks out and write another wish later.

### Say yes, and what happens then

Choose who writes the changes and press **Yes, start these tasks**. Each becomes a run of yours in its project, under that project's rules and with its checks. **Your yes starts the work and approves none of it**: every change still waits for its own approval.

- **A task starts once the ones it builds on are merged**, so its agent finds their code. Tollgate looks once a minute. Tasks that don't need each other start together, but never two in the same project.
- **The road shows each task as a truck**: at the agent, in the checks, at your gate or merged. Below it stands what waits for you. Your dashboard lists it as well.
- **If a task stops** or you decline its change, the ones behind it wait, and the others go on. Press **Try it again**, which starts a new run with the same task, or **Go on without it**.
- **If a task can't start**, such as when its project was removed, the page says why. Put it right and press **Start it again**.
- **Don't start the rest** leaves out every task that hasn't started. Runs that are under way stay.

Only someone who sees every project of a wish sees the wish. Of them, everyone who may start runs can correct the plan and say yes, and the runs are then theirs. If [only some people see a project](#people), the tasks of the others don't name it. The files are deleted once the tasks start, and the agents of the tasks don't get them: what they need from a file has to stand in the plan.

## Runs

### Start one

Press **Start a run** on the Runs page. If it touches several projects, [write a wish](#from-a-wish-to-tasks) instead. Write the task yourself, or [pick a ticket](#pick-a-ticket) on GitHub, GitLab, Jira, Linear or your company's [own system](#a-system-you-built-yourself). The run starts from the project's branch, which **Start from** shows. Change that only to start from another one. Then choose what may come of it:

| Mode | What the agent does |
| --- | --- |
| Analyze | It reads and reports, and changes nothing |
| Assist | It makes a change, which is checked and delivered nowhere |
| Build | It makes a change, which is checked, approved and delivered |

#### Start one from a report

A run in **Analyze** mode ends in a report. On its page:

1. **Tick the points** you want fixed. Each has a place for your note to the agent, and one below is for all of them.
2. Press **Fix these points**. The form of a new run opens with the task written: what you ticked, word for word, and your notes. Nothing has started yet, so read it and write into it what else the agent should know.
3. Press **Start run**. It is a run like any other: checked, and delivered after your approval.

The numbers above the report show which points have a run and whether it is at work, waits for you, is done or was stopped. The agent looks each point up in the code first, and leaves alone what turns out not to be true. If something in the report was hidden from readers, the form shows it and the agent doesn't get it.

#### Start one without the page

With a command, or with the API through `POST /api/runs` ([STABLE.md](STABLE.md#the-api)):

```sh
./tollgate tollgate:run 1 --ticket 'Fix the rounding' --as you@example.com --agent claude-code
```

### Choose the agent

Pick it when you start a run, or name it with `--agent`:

| Agent | What it is | It needs |
| --- | --- | --- |
| `claude-code-local` | Your own Claude Code, on your computer | [A Claude plan](#work-with-your-claude-plan) |
| `claude-code`, `codex`, `gemini` | Claude Code, Codex CLI or Gemini CLI in a sandbox | An image with the CLI in it, and a model route to Anthropic, OpenAI or Google |
| `acp` | An Agent Client Protocol agent | The project's command that starts it |
| `command` | Any command, with the ticket in `TOLLGATE_TICKET` | The project's command |

[`images/`](https://github.com/yousefkadah/tollgate/tree/main/images) has a pinned image for each CLI, tested with the real one. Each provider's key goes only to its own servers. To use another key, a proxy or your own models, name the key and its server in `TOLLGATE_MODEL_KEY_HOSTS`. The gateway refuses tools that run at the provider, such as web search, because they would reach past the sandbox.

### Give a big task to a team

One agent is best for a small task. For a big one that splits well, such as an API, its page and its docs, choose **A team** when you start a run.

1. **The lead plans.** One agent reads the code and splits the task into parts. Each part has a task and the only files its agent may change. The lead can change nothing itself.
2. **You start the plan.** Its page shows who would do what. Press **See how it will go** to watch it play out first. Change a part, take one out, add one, or let one agent do it all. Starting the plan approves no code. If you'd rather not be asked, choose **Start at once**.
3. **The agents work,** at the same time where the plan lets them, each in its own sealed copy with every other file locked. Agents of a later step see what the earlier ones made and what they said.
4. **You approve one change.** Tollgate joins the parts itself, holds the whole change to your rules, runs every check on all of it, and asks you once.

If one part fails, the team stops, and its page says which part and why. If the checks fail, or you send the change back, one agent goes on from what the team made. A team uses more of your plan or budget than one agent would.

With Claude Code on your computer, **Start Claude Code** on the run's page or one command runs the whole team: it plans, shows you the plan there, and starts the agents side by side. Nobody sits beside them, so they can read and edit files in their own copy and can run nothing.

From a terminal or the API, use `--team` or `"team": true`, and `--start-at-once` or `"start_at_once": true` to skip reading the plan. The rules set how many agents may share a task: up to 8, 4 when none says, 1 for no teams.

### Have another agent write the tests

An agent that writes both the code and its tests grades its own work. Turn on **Another agent writes the tests first** when you start a run, for one agent or a team:

1. **One agent writes the tests** from your task. It can change nothing but tests, and there is no code for it to copy from.
2. **Tollgate locks them and tries them** without the code. A check that fails now shows that the tests ask for something new. If all of them pass already, the run's page says that they prove nothing about this change.
3. **Another agent writes the code.** It finds the tests in its copy and has to make them pass. It can't change, add or delete one.
4. **You approve one change,** with the tests and the code in it. Beside the button you see which checks failed without the code and pass with it.

If the checks fail, only the code is worked on again. If you send the change back, the test writer reads your notes first.

Your rules say where tests are, under **Tests**. If they keep every agent from your tests, the start form offers **Let a test writer in**: a rule change you read and approve, after which whoever writes the code still can't touch them. The rules can also ask for a test writer in every run. From a terminal or the API, use `--tests-first` or `"tests_first": true`.

### See what an agent gets

**Agents** in the menu answers four questions about a project:

| Question | What you see |
| --- | --- |
| **What does it read?** | The files it gets before your task, how long each is, and the lessons and security lists |
| **What can it do?** | Commands, the internet, services, and the project's skills |
| **What is closed to it?** | Where it may write, what it may never touch, and what it may spend |
| **Who checks it?** | The checks, the reviewers and the people that look at its change, and how often the first attempt passed |

Each has a tick, or a mark if something needs a look. At the top the page says whether the project is ready, and the first thing to fix stands open. Press a question for its answer and **Show all of it** for every name, or **Drive through** to see one after the other. Above them you choose how the agent starts, because that changes what it gets:

- **In a terminal and in the sandbox,** Claude Code reads the project's `CLAUDE.md`, the files that one names and `.claude/rules`. It reads `AGENTS.md` only if there is no `CLAUDE.md`. Codex reads `AGENTS.md`, and Gemini CLI `GEMINI.md`.
- **With the button on a run's page,** Tollgate gives Claude Code the same files with your task, as they were when the run began. The settings and hooks in the folder stay out, so that nothing there can start by itself on your computer. A file that is too long stays out as well, and Claude Code is told to look up in it what your task touches.

With **All projects** chosen, those with a file that is too long for an agent come first. Tollgate reads only what is committed on the project's branch, and shows names and lengths, never what the files say.

### Let Claude shorten a long instruction file

Instructions grow until agents can't take them in. Claude Code itself warns from 40,000 characters on, and Codex stops reading after 32 KB. The page says which file is too long, and **Let Claude shorten it** opens the form for a run that helps. Nothing starts before you press **Start run** there.

1. **Tollgate moves the old text first,** word for word, into a file beside it: `CLAUDE.md` goes into `CLAUDE-in-full.md`. Agents don't read that one at their start.
2. **The agent writes a new `CLAUDE.md`** with what every task needs. For everything else it names the heading in the long file, so that an agent finds it by searching.
3. **You read the new text** on the run's page, and approve it like any change. The page says how long it was and is, and whether the old text is still there word for word. If it isn't, it says so, and shows every line that went.

Such a run can change those two files and nothing else, whatever your rules allow. They still hold: if they close one of the two to agents, no run starts, and the page says so. It works for `AGENTS.md` and `GEMINI.md` too. Read the new text with care, since every later agent goes by it: Tollgate can prove that the old one is still there, and not that the new one names all that matters.

### Watch agents work together

Further down, the **Agents** page plays a made-up task with a planner, a tester, a coder, a checker and you. Press **Play**, or **Next** for one step at a time. **A mistake is found** shows what happens then: the checker tells you, never the coder. You send it back with a note, and the whole way is gone again. Nothing is started and nothing costs anything. To have a task of your own worked on like that, [give it to a team](#give-a-big-task-to-a-team).

### Let agents learn from each other

Every agent starts from nothing, so it finds out the same things again: a command that has to run first, a setting the tests need, a place that looks right and isn't. **Lessons** in the menu pass that on:

1. **An agent leaves a lesson** beside its change, in a sentence or two. Most runs have none.
2. **You approve the change** as always. If the checks fail, or you decline it, its lessons count for nothing.
3. **You keep the lesson,** in its words or yours, or dismiss it. Nothing waits for it.
4. **The next agent is told,** below its task. The page shows the exact words it reads.

When a later run finds that a lesson no longer holds, the page says so and you decide. You can write a lesson yourself, or have Ask AI word one. Press **What if…** to see what happens when the checks fail, or when a file tries to plant an order in a lesson.

Lessons are advice. They change no rule and no check, agents that review a change aren't told them, and they stay in their project, 20 at most. To turn them off, open **Agents and models** in the rules.

### Stop a run

Press **Stop** on its page. Whoever started it can, and so can anyone who may decline its change. Its sandbox is killed within seconds, on this machine or on a worker, and it can't spend any more.

With Claude Code on your own computer, **Stop** only stops Claude Code and keeps what it changed. **Give the run up** ends the run.

## Before you approve

The run's page has the change file by file, with the words that changed marked. You approve it by typing the code of one hash, which covers the source, the change, the checks and the rules. Instead you can:

- **Send it back** to the agent with notes. The next attempt starts from the same source with your notes in its task. It is checked again and needs its own approvals, up to the attempts your rules allow, three unless they say otherwise. The page then marks what is new since the last attempt.
- **Decline it,** and say why.

If the change touches what later agents are told, such as `CLAUDE.md` or a skill, or an agent's settings, an amber note above the code says so and leads to it. Settings and hooks can start programs on the computer of whoever opens the project with an agent. To keep agents away from these files, protect them in the rules.

The page also says who can still approve. Tollgate tells them as soon as the change waits, by email, Slack or Teams.

### Have it explained

An agent can explain a change above its files: what happens before and now, and what it does to speed. For a run on your own Claude plan, `tollgate:claude` offers it when the checks pass, and `./tollgate tollgate:guide <run>` does it later, with Claude only able to read. To have an agent explain every change, pick one under **Guide** in the rules, or write `{"review": {"guide": {"agent": "claude-code"}}}`. The guide counts for nothing in the approval.

### See the bug before the fix, and gone with it

Your checks were green with the bug in the code, so green checks don't show that it is gone. While the checks of a run on your own Claude plan run, `tollgate:claude` asks whether another Claude should show the bug, and `./tollgate tollgate:proof <run>` does it later.

1. **Another Claude writes the steps** that show the bug. It reads your task and the old code, and never the fix.
2. **Tollgate runs them twice,** in the sandbox of your checks: on the old code, where the bug has to show, and on the new.
3. **You see both side by side** where you approve: what was done, what came out and what should have. It says so when the bug is still there, when nobody can tell, and what the steps don't check.

In a trial on ten fixes from the past of a real project, the bug showed on the old code every time, and so did all ten fixes we had made wrong on purpose. It shows that this one bug is gone and nothing more, so it counts for nothing in the approval. A bug that needs the internet or a real screen can't be shown this way. It takes a few minutes and a little of your plan.

### Avoid the usual security holes

Most break-ins use the same few holes: a login that lets anyone guess, an admin page that only hides its buttons, a newsletter that carries anybody's links. The **Security** page has lists against them in plain words: login and sign-up, super admin and roles, customer data, marketing messages, payments, file uploads, API keys and webhooks, and forms. They work at three moments:

1. **Before the work,** the agent gets the lists your task touches. The start form shows which, and why. Add another with a click.
2. **Before you approve,** another agent goes through each point and says whether the change meets it, where, and what to do if it doesn't. You tick each open point, or press **Have the agent fix the open points**.
3. **For a project you already have,** press **Check** on the Security page. An agent reads the whole project and lists what is open, the worst first. One click starts a run that fixes a point.

With your own Claude plan, `tollgate:claude` offers the check when a change passes, and `./tollgate tollgate:security <run>` does it later. To have an agent check every change that is about one of the lists, pick it under **Security check** in the rules, or write `{"review": {"security": {"agent": "claude-code", "approvals": 2}}}`. An open point then needs that many approvals, and so does a check that gave no answer.

Type a task under **Try it** on the page to see all three moments. An agent finds a lot and not everything, so this doesn't replace a security test by a person.

### AI reviewers

They are inputs to your decision, never approvers. With `{"review": {"reviewers": [{"name": "security", "agent": "claude-code", "role": "chief_engineer"}]}}`, Claude Code reads every change in its own sandbox and answers with its findings. A high finding, or no usable answer at all, means a chief engineer must approve too. Findings add to the risk score with their reasons, but nothing a reviewer says can approve a change or lower what it needs.

## After you approve

### A project in a folder

The run's page goes along until the change is merged: onto a new branch, committed, pushed, on to the pull request and back to your main branch. It looks in the folder, ticks off what is done and gives you the command that comes next. If a file isn't as you approved it, it says so.

One command goes all of that way with you. It shows each Git command and asks before it runs it. Leave whenever you like, and the same command goes on from there.

```sh
./tollgate tollgate:take-home <run>
```

### A project on a code host

The change arrives as a pull or merge request: ready for review if you work alone, a draft in a team, or as your rules say. The run's page then shows every check your other systems run there, such as CI, Snyk or SonarQube. Your rules can name the ones that Tollgate's own check waits for. Require `tollgate` on your code host, and nothing merges before that. Tollgate asks every fifteen minutes what became of each open request, and flags one that was merged with commits added after delivery.

## Rules

They are a form, one section each for paths, checks, approvals, agents and models, budget and proposals, and a side panel lists your changes in plain words as you go. The same rules are a tab away as JSON. Rules come from the organization, a team and a project, and a lower level can only tighten them.

### Change the rules

**It takes two people, except when there is only one.** While you are the only member of your organization, you approve your own rule changes, after reading what they change. Each is marked as self-approved. As soon as someone else joins, a second admin is needed again, also for a change you proposed before. An organization people join through single sign-on always needs two.

A version's replay shows which of the runs you had it would now stop or allow. If it would stop every run on some projects, because their code is more sensitive than it allows, its page names them before anyone approves it.

### Say who must approve

```json
{
  "review": {
    "approvals": 2,
    "sensitive": ["src/billing/**"],
    "require": [{ "paths": ["migrations/**"], "role": "chief_engineer" }],
    "high_risk": { "approvals": 3 }
  }
}
```

This asks two people to approve every change, a chief engineer to approve any migration, and three people once the change's risk score reaches 50. The run's page shows the score, the reason for every point and what is still needed. Delivery counts the approvals again.

### Databases for checks

Checks that need a database or a cache get it from the rules, never from the repository. In the **Checks** section, add PostgreSQL, MySQL or Redis, or any image pinned by digest, with its port, its settings and what checks get to connect, such as `DATABASE_URL=postgres://app:{password}@postgres:5432/app`. `{password}` becomes a password made for that run.

Each verification starts its own services on a network that reaches nothing else, runs every check beside them and removes them after. Agents get copies of their own only where the rules turn that on. The local and E2B sandboxes can't keep services apart, so they refuse runs that need them.

### Keep your rules in Git

Link a policy repository on the Rules page: a code host you connected, a repository, a branch, and a folder with one JSON file per rule set. Download any rule version as its file to start from what is in force. Every five minutes Tollgate reads the branch's tip, never a pull request, and each file whose rules changed becomes a draft. A draft changes nothing until one admin proposes it and a second approves it. So whoever can push to the repository can't change the rules alone. Files Tollgate can't read are listed with why.

### Compare another agent or model

Any level of the rules can name a challenger, an agent, a model route or both, and the share of build runs to send to it. Nobody picks which changes go: each change draws once, and every attempt of it stays on its side. A challenger runs only where every level allows it, and its runs go through the same gate. The Metrics page sets it beside the usual route, over the runs in the same projects and the same time. It only reports: making the challenger the usual route is a rule change for a person to approve.

## Autopilot

It shows three switches for each project, all off until your rules turn them on:

- **Retry failed checks.** When a required check fails, the agent tries again from the same source, told the end of what the check printed. A change that broke a rule, or the same change handed in again, isn't retried.
- **Start marked tickets.** Label an issue `tollgate` on GitHub or GitLab, or a ticket on Jira or Linear, and Tollgate starts it, one at a time unless your rules allow more. Tickets written by someone outside your team, by a bot, or hiding text wait for you. Each ticket starts once.
- **Follow up on pull requests.** When a check fails on a pull request Tollgate delivered, or someone on your team comments on its code, the agent tries again, told so. You approve the new change, and it goes to the same pull request as one more commit. Comments from outside your team, from bots or hiding text are left out, and the run's page says which. If someone added commits to the pull request, Tollgate leaves it alone. A GitHub token needs leave to read Actions for this, or only comments are answered.

**Turn it on in the rules** opens the form with the switch already set. For marked tickets you then name the tracker and the agent, and runs start in your name: your budget pays, and where the rules say so, someone else approves.

**With your own Claude plan, no API key needed.** Choose Claude Code on your computer as the agent. Tollgate prepares each run, shows it on your dashboard and sends you a message. Read the task, then press **Start Claude Code** on the run's page, or open it with the one command there. A run nobody starts ends after seven days.

`./tollgate serve` looks for marked tickets every minute and at open pull requests every five, with no cron entry needed. `./tollgate tollgate:start-marked` and `./tollgate tollgate:follow-up-requests` do each once.

Approving stays yours. Shipping a change with nobody approving it is not part of Tollgate.

## Your other systems

### Code hosts and trackers

On the **Integrations** page, press **Connect GitHub**. GitHub makes a private app for you with only the permissions Tollgate uses, you choose the repositories, and GitHub sends you back. There is no token to copy, and you can take it back on GitHub at any time.

- **Your company's own GitHub** works the same way: press **We have our own GitHub server** and give its address, also one that ends in `ghe.com`.
- **Jira, GitLab, Linear, Sentry, Datadog and Bitbucket** need one press: allow Tollgate there, and you come back connected. For Datadog you first press the address you use. If you have several Jira sites, or are in several Sentry organizations or Bitbucket workspaces, Tollgate then asks which one it may use. What is connected stays where it is until you press another one.
- **Azure DevOps** and **PagerDuty** connect the same way, and so does a GitLab or Sentry server of your own. The first time, the page walks you through telling the service about your Tollgate. Linear needs that too if your Tollgate isn't on port 8000 of your own computer, and GitLab if it runs on a server.
- **A Jira server of your own** and Datadog's sites for governments take a token. The page opens the right form there. A token works for the others too.
- **Several accounts of one code host** can be connected side by side, such as your own GitHub and your company's. Each project uses its own.

Jira is connected through Atlassian's server for AI tools, which your company's Atlassian administrator can switch off. Then press **Another way** and use a token. If Atlassian's page lists no site to choose, the account you are signed in with there has no Jira. Sign in with the one that does.

Bitbucket lets only an app with a secret sign people in, and Tollgate has none, because everyone can read its code. So on your own computer that sign-in goes through [Tollgate's sign-in server](https://github.com/yousefkadah/tollgate/tree/main/sign-in-server). It adds the secret, keeps nothing and never sees your code. If you would rather do without that server, use a token.

Allow Tollgate at a service only when you have just pressed **Connect** here. Its name there is for every Tollgate, so a link or a code that somebody sends you could let theirs in.

If your Tollgate runs on a server, [its guide](SERVER.md#connecting-your-services) says what Jira, Bitbucket and Slack need there once.

### A system you built yourself

Your tickets may live in a CRM or a tracker that your company built. Tollgate can start runs from them as it does from Jira's. Press **Connect** at **Your own system** and give the address where it describes its API, or of its server for AI tools. You allow Tollgate there and come back connected. Then everyone who may start runs sees the open tickets and tasks when they start a run or write a wish, with who has them, when they are due and which already have a run.

Your system needs three things. Show them to whoever runs it:

- **An API or a server for AI tools,** with an `https` address. An API needs a file that describes it ([OpenAPI](https://www.openapis.org) 3) and that anyone may read. Its address often ends in `openapi.json`. A server for AI tools speaks [MCP](https://modelcontextprotocol.io), and if Claude or ChatGPT can already use your system, it has one.
- **A list of the tickets or tasks, and a way to read a single one with its text.** In an API these are two `GET` requests, such as `/tasks` and `/tasks/{id}`. Tools are called like what they do, such as `list-tickets` and `get-ticket`, and say that they only read (`readOnlyHint`). One tool may do both, with an `action`. Tollgate uses nothing else, so it changes nothing in your system.
- **A sign-in on that same server** that takes in new apps by itself (OAuth with dynamic client registration). An API takes them in at `oauth/register`, beside its other requests, and Tollgate asks there only for the permissions to list and read tasks. If it sends people back only to addresses it knows, it has to allow your Tollgate's. The page shows which one that is, and has a button to copy it.

Without such a sign-in, make a key there and press **Use a token instead**.

**Give it its name and its logo.** Whoever runs Tollgate can say once what your system is called, in `.env`:

```sh
TOLLGATE_SYSTEM_NAME="Acme CRM"
TOLLGATE_SYSTEM_URL=https://crm.example.com/openapi.json
TOLLGATE_SYSTEM_LOGO=storage/app/crm.svg
```

After a restart it stands among the trackers under its own name, like Jira does. **Connect** goes straight there, and nobody types an address. The logo is an SVG, PNG, JPEG or WebP file, best a square one, and can be left out.

The address may also be the one of its server for AI tools, such as `https://crm.example.com/mcp`.

If the page says that your system keeps its tasks from Tollgate, its API may be switched off there, or whoever allowed Tollgate may not see the tasks. Once that is right, press **Check now**.

**Tollgate sees what the person who connected it sees there,** and shows that to everyone here who may start runs. So let someone connect it who sees the team's tasks, and nothing that the team shouldn't see. An organization connects one such system. Starting marked tickets by themselves doesn't work with it yet.

Each connection shows its account or its address, what it reaches and which projects use it, and Tollgate checks it daily. If one stops working, its card says why and connects it again, the same way or another. **Disconnect** first names what stops, and in which projects.

Then add the project on the Projects page, or from a terminal:

```sh
./tollgate tollgate:project <organization> <name> --host github --repo owner/name \
  --image 'node@sha256:…' --agent-arg claude
```

For Azure DevOps, `--repo` is `project/repository`, and for Bitbucket Cloud `workspace/repository`. For `codex` or `gemini`, put that in place of `claude`. A project for an agent of your own gives its command, one `--agent-arg` for each word.

### Proposals from production

Tollgate can propose improvements from what went wrong in production. It reads three sources, and only reads:

- **Sentry:** a regression test for each error the project's Sentry project resolved.
- **PagerDuty:** an alert for each resolved incident a person opened, since no alert caught it, and a runbook for each one an integration opened.
- **Datadog:** a runbook for each monitor that fired in the last 14 days and is OK again.

Say what belongs to a project on its page. On the **Projects** page, press **Change** beside it and look for **What it hears from production**. Press **Choose**, and then its Sentry project, PagerDuty service or Datadog tag in the list. Tollgate takes only one that it can read, and says what was there in the last two weeks.

The page also shows what is still missing. The service has to be connected, the project's own place there chosen, and your rules have to ask for what it leads to. **Ask for it in the rules** opens them with that turned on. They apply once they are approved, and until then Tollgate proposes nothing. If a service couldn't be read at the last look, the page says that too.

Rules can ask for something and protect every place it could go to, such as all tests. Then the page names the rules that are in the way and leads you to them. A proposal like that can't be started before they change.

In a terminal, give only the sources the project uses. One you leave out isn't read any more:

```sh
./tollgate tollgate:signals <organization> <project> --sentry <slug> --pagerduty <service ID> --datadog <tag>
```

Rules turn each kind on under **Proposals from production**, and say where it may write. That opens nothing else: what your rules protect stays protected. In JSON: `{"improvements": {"tests": ["tests/**"], "alerts": ["monitoring/**"], "docs": ["docs/runbooks/**"]}}`.

Every hour the proposals are listed on the **Proposals** page. **Look now** on the project's page doesn't wait for that. Someone who may start runs reads one and starts it, and the run goes through the same gate as any other, able to change only that kind's paths. The agent's task holds only a few fields, such as an error's message and where it happened. It never holds variables, request data, incident descriptions or monitor messages.

Two weeks after the change merges, Tollgate asks the source once whether the error, the incident or the monitor came back, and the page says so. Not seen again isn't proof of a fix. `./tollgate tollgate:follow-up-proposals` does it by hand.

### Notifications

Tollgate tells people when they're needed, and only those who can act: when a change waits for someone who can approve it, when a rule version waits for a second admin, when a proposal waits to be started, when a run waits for them to read its plan or to start their own Claude Code, when that stopped and needs them, and when a run they started fails or is stopped.

On the **Notifications** page, each person picks what reaches them by email, in Slack and in Teams. For Slack, press **Connect** and choose the channel there, or only yourself. If Slack asks for your workspace first, give the first part of its address, such as `acme` for `acme.slack.com`. On your own computer that goes through [Tollgate's sign-in server](https://github.com/yousefkadah/tollgate/tree/main/sign-in-server) as well, and the messages go straight to Slack. Teams takes an address: open the menu of a channel there, then **Workflows**, and take **Send webhook alerts to a channel**. Slack can take one too. A chief engineer can share channels with the whole organization or one team, in the same way. A message carries the title, the project, the risk score, what is still needed and a link. It never carries the change, the task or hidden text, and nothing can be approved from it.

Email goes to the log until you choose a provider: set `MAIL_MAILER=resend` and `RESEND_API_KEY`.

**Signed webhooks** send the same events to other systems. Each request carries `Tollgate-Event`, a `Tollgate-Delivery` ID that stays the same across retries, and `Tollgate-Signature: t=<unix time>,v1=<hex>`. To check it, compute the HMAC-SHA256 of `<t>.<raw body>` with the channel's secret, compare it with `v1` in constant time, and refuse a `t` more than five minutes old.

### Exports

Compliance teams can get Tollgate's record where they keep everything else. On the **Exports** page a chief engineer adds a destination: Splunk, Datadog, Elasticsearch, any HTTPS endpoint that takes signed JSON, or an S3-compatible bucket.

It gets the whole record so far, then each event within a minute or so: every run's journal with its hashes, each delivered change's signed evidence, and the organization's own journal of rules, exports and retention. A receiver can work out every hash again and check that nothing was changed, dropped or reordered. A repeat can be dropped, since records are keyed by hash. HTTPS deliveries carry `Tollgate-Signature`, as [webhooks](#notifications) do.

Nothing exported holds the change, the task, hidden text, tokens or keys. The notes someone sent a change back with go as written. Set a retention period, and a bucket with Object Lock keeps each object for that long. A destination that's down never holds up a run, and the page shows how far behind each one is.

## Where agents run

### A stronger sandbox

Agents run in Docker containers by default. To keep them further away from the computer's kernel, install [gVisor](https://gvisor.dev/docs/user_guide/install/) or [Kata Containers](https://katacontainers.io/) for Docker and set `TOLLGATE_SANDBOX=gvisor` or `kata`. Rules can require one with `"sandboxes": ["gvisor", "kata"]`, and runs then stop on any machine without it.

### Hosted sandboxes

To run agents and checks in [E2B](https://e2b.dev)'s microVMs, set `TOLLGATE_SANDBOX=e2b` and:

- `TOLLGATE_E2B_API_KEY`
- `TOLLGATE_E2B_TEMPLATES`: each pinned image and the E2B template built from exactly it
- `TOLLGATE_E2B_GATEWAY_URL`: the control plane's public `https://` address, the only place a sandbox may reach

A run there sends E2B the code, so only rules that name `e2b` among their sandboxes accept it. Agents run as a user without `sudo`. ACP agents can't run there yet.

### Other machines

Workers run agents and checks for one Tollgate. Set `TOLLGATE_EXECUTION=workers` there and register each machine:

```sh
./tollgate tollgate:add-worker <organization> --name build-1 --location private --max-data-class internal
```

It prints the worker's token once. On the machine, set `TOLLGATE_COORDINATOR_URL`, `TOLLGATE_WORKER_TOKEN`, `TOLLGATE_GATEWAY_HOST` and `TOLLGATE_GATEWAY_PORT`, then run `./tollgate tollgate:worker`. Workers ask for jobs, and nothing connects to them. A run's checks never run on the worker that ran its agent, so register at least two. Tollgate rebuilds every change a worker sends back on its own copy of the source, and counts a report only for the checks the run needs. [SERVER.md](SERVER.md#a-server-and-workers) has all the steps.

### On Linux

With Docker Engine, an agent in a sandbox reaches the model gateway through a listener that Tollgate opens on Docker's bridge for that run alone, so the console stays on 127.0.0.1. If a firewall blocks containers, let `docker0` in. Rootless Docker needs `TOLLGATE_GATEWAY_HOST` set to an address its containers can reach. If nothing answers there, the run ends before its agent starts and says so. The listener is tested, but no agent has gone through it on a Linux computer yet.

### Timed jobs and the queue

`./tollgate serve` runs its timed jobs itself, once a minute. For a Tollgate with no web server, `./tollgate schedule:work` or a cron entry with `./tollgate schedule:run` does. They may run beside `serve`: each job still runs once.

`.env.example` sets `QUEUE_CONNECTION=sync`, which needs no queue worker. A run that a page or the API starts then goes on inside `serve`, so let it finish before you stop `serve`, while `tollgate:run` waits for its own. With a queue worker (`./tollgate queue:work`), set it to `database`.

## Look back

### What became of each change

Two weeks after a change merges, Tollgate reads the branch it merged into and holds the approved change against it, file by file: kept, reworked or reverted. The **Metrics** page breaks that down by risk and lists the changes that weren't kept. If low-risk changes come back as often as high-risk ones, it says that the score isn't telling them apart. These audits change no rule.

### A scorecard for each agent

For each agent on each model route: what became of its runs, how often a person approved its first attempt, what the audits found, what it spent per kept change and how long delivery took. Each run counts once, under the agent and route it ran with. A scorecard with fewer than ten runs says it is too few to compare. Scorecards only report: choosing another agent is still a rule change.

## Several projects

### Say which one uses which

Do that on the **Projects** page, and Tollgate draws how they fit together. A change's page then names the projects that use the changed one, and its guide says what the change may mean for each. Once the change waits for approval, one click opens a run there with the task written from it, for you to read, edit and start.

The new change then waits for the first: Tollgate's check on its pull request passes only once the other one is merged. You approve each change by itself.

### Have an agent study how they are built

On the **Structure** page, press **Study my projects**. Your own Claude Code reads them together, or in the sandbox the agent your rules name, such as `{"study": {"agent": "claude-code"}}`. It maps the parts of each project and suggests changes that would make them easier to work on, each with the reason, the places and the size. It can only read.

Start a suggestion and it becomes an ordinary run. Or turn it down and say why: the next study is told, so it doesn't suggest it again. A suggestion that needs files your rules keep from agents is marked for a person to make.

### Change or remove one

A project's name, branch and image can be changed on the Projects page, and a project can be removed. Its history stays, and you can bring it back. In a team, whoever runs Tollgate does it with `./tollgate tollgate:change-project`, which also sets how sensitive its code is, and `./tollgate tollgate:remove-project`.

## People

- **Invite someone** on the **People** page, change what they may do or remove them. A picture shows what each role may do.
- **A say needs two.** Once you aren't alone, someone who gets a say in approvals or rules needs a second person's OK. You send them the link, and the second person gives them a code, so nobody can make up a colleague. With single sign-on, your identity provider does all of this. With Microsoft or GitHub, those say who someone is, and you give the role.
- **Who sees which project.** A project is open to everyone in the organization, until you choose the people it is for. For anyone else it isn't there.
- **Signing in.** The three dots beside your name, at the foot of the menu, open **Your sign-in**, **Your accounts** and **Log out**. Turn on a second step under **Your sign-in**. API tokens are there too: each ends on a date, and you can cancel it at any time.
- **Who did what.** The **Activity** page tells it in plain words: who approved, who changed a rule and what it was before, who let whom in.
- **Backups.** One file a day, checked and shown on the **Exports** page. `./tollgate tollgate:restore` puts one back into an empty Tollgate ([SERVER.md](SERVER.md#backups)).

### Sign in with Microsoft

If your company has Microsoft 365, people can come in with the account they use for Outlook and Teams. Tollgate learns who they are and gets no access to mail, files or anything else.

**Set it up once.** Open **People** and press **Set it up** beside Microsoft. You need to be a chief engineer here, and somebody who may register apps in your company's Microsoft.

1. **Register Tollgate at Microsoft.** The page opens the right place and gives you the name and the address to copy.
2. **Say which company and which app.** Enter your work email and the ID that Microsoft shows for the app.
3. **Try it with your own account.** You come straight back. If you work here alone, the button is on the login page now.
4. **A second person agrees,** if several people work here. It waits on the dashboard of everyone who approves rules. They look up at Microsoft who owns the app, because its owner could sign in as anyone who uses it.

If you name another app later, the one before stays in use until all of this is done for the new one.

Then the page asks whether that account is your own way in from now on. Your password stops working if you say so.

**Someone new** presses the button on the login page and waits. You see them on your dashboard and under **People**, and give them a role or turn them away. For a role with a say in a team, a second person agrees and tells them a code. **From another company** beside a name means that they are a guest in your company's Microsoft.

**Someone who has an account with a password** logs in with it, opens **Your sign-in** and connects Microsoft there. An account is never opened by its email address alone. If the address belonged to someone who left, whoever has it now gets an account of their own.

**Someone who left** is out within 12 hours of their account being closed at Microsoft. If it can't wait, remove them under **People** too.

**Turn it off** at the bottom of the same page. It says first who goes back to a password and who can't get in any more. Remove whoever left your company under **People** before that, because Microsoft no longer says so afterwards. If Microsoft is down, `./tollgate tollgate:reset-password <email> --without-microsoft` gives someone a password.

Microsoft sends people back only to an address with `https`, or to `localhost`. So for a team, Tollgate has to run [on a server](SERVER.md).

### Sign in with GitHub

Developers can come in with the account they already use for your code. Only members of your organization at GitHub can. Use it beside Microsoft or alone. Someone comes in with one of the two, never with both.

**Set it up once.** Open **People** and press **Set it up** beside GitHub. You need to be a chief engineer here and an owner of the organization at GitHub. There is nothing to copy.

1. **Let GitHub make the app.** Check the name of your organization and press **Go to GitHub**. There, press **Create GitHub App**. Everything is filled in.
2. **Install it and try it.** GitHub goes on by itself. Press **Install**, then **Authorize**, and you are back. If you work here alone, the button is on the login page now.
3. **A second person agrees,** if several people work here. They look up at GitHub whether the app belongs to your organization, and who its owners are.

The app sees who is a member and their email address. It sees none of your code. It isn't the app Tollgate reads your repositories with, and changes nothing about that one.

Everything else is [as with Microsoft](#sign-in-with-microsoft): someone new waits for a role from you, whoever has a password connects their account under **Your sign-in**, and you can turn it off. Someone you take out of the organization is out here within 12 hours. If GitHub is down, `./tollgate tollgate:reset-password <email> --without-github` gives someone a password.

If your Tollgate moves to another address, such as from your computer to a server, let GitHub make a new app on the same page. The page tells you. GitHub sends nobody back to the new address before that, so log in with a password for it. If everyone in charge signs in with GitHub, run `./tollgate tollgate:reset-password <email> --without-github` for one of them first.
