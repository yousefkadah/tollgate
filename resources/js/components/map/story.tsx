import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { agentName } from '../agents';
import type {
    AgentRun,
    GatewayRequest,
    LoopRules,
    PartOf,
    Project,
    RunEvent,
    RunStep,
    ShownGuide,
    Team,
} from '../../types';
import { Hash } from '../Layout';
import type { UsingProject } from '../changes/UsedBy';
import { readPatch } from '../changes/patch';
import { type Checking, left, time } from '../checks/words';
import type { RunLessons } from '../lessons/types';
import { StartClaude } from '../ownComputer/Start';
import { type Claude, atWork as titleOf, closed, doesNow, soFar, startsHere, whyItStopped } from '../ownComputer/words';
import { LinkPaths } from '../projects/LeftOut';
import type { RunProof } from '../proof/words';
import { OWN_COMPUTER, dollars } from '../rules/summary';
import type { RunSecurity } from '../security/types';
import { type Home, current, explain, headline, isHome } from '../takeHome/way';
import { isDone, proofs, verdict } from '../teams/plan';
import { tokens } from '../tokens';
import { type Movement, type Place, hostNames, inWords, lasting } from './LoopScene';
import type { NoteRow, Tone } from './drawing';

/** What the run's page knows that its map tells. */
export interface Told {
    run: AgentRun;
    project: Project;
    steps: RunStep[];
    events: RunEvent[];
    gateway: GatewayRequest[];
    loopRules: LoopRules | null;
    /** Whether an agent still has to hold the change against its security lists. */
    checksSecurity: boolean;
    /** How much of their week the person reading this used, when their own plan pays for the run. */
    week: { used_percent: number | null; limit_percent: number | null } | null;
    /**
     * How the agent's work on a person's own computer stands: whether it is this person's, whether
     * Claude Code is open or at work there, whether it was before, and what they can do with it
     * from this page.
     */
    ownComputer: { yours: boolean; opened: boolean; begun?: boolean; claude?: Claude | null } | null;
    requester: { name: string; you: boolean };
    /** Who approved the change, in the order they did. */
    approvers: string[];
    /** Whether the change comes to the person reading this once it is ready. */
    mayDecide: boolean;
    canApprove: boolean;
    approvedByYou: boolean;
    /** How many approvals the change has, of how many it needs. Unknown until it is scored. */
    approvals: { have: number; need: number } | null;
    declinedFor: string | null;
    /** The agents that share the task, when several do. */
    team: Team | null;
    /** Which part of a team's task this is, on the page of one of its agents. */
    part: PartOf | null;
    /** The attempt that answers the notes this one was sent back with. */
    next: { id: number; number: number } | null;
    /** The most model calls the page is sent. */
    mostCalls: number;
    /** How far the approved change is in the folder it was made for, once Git looked there. */
    home?: Home | null;
    /** How far the checks are, while they run. */
    checking: Checking | null;
    /** The security lists the change is about, and what a check of it said. */
    security: RunSecurity | null;
    /** An agent's explanation of the change, or how to get one. */
    guide: ShownGuide | null;
    /** The bug its task tells of on the old code and on the new, or how to see that. */
    proof: RunProof | null;
    /** What its agents were told by earlier runs. */
    lessons: RunLessons | null;
    /** The projects that use this one. */
    usedBy: UsingProject[];
}

/** The part of the loop's rules that a step is about. */
export type RuleKey = 'protected' | 'links' | 'checks' | 'reviewers' | 'approval' | 'attempts' | 'limit';

type Fact = [string, ReactNode];

/** One step of the run, told in plain words and drawn on the map. */
export interface Story {
    at: Place;
    title: string;
    text: string;
    tag: string;
    tone: Tone;
    facts: Fact[];
    moving: Movement[];
    note?: { title: string; rows: NoteRow[] };
    rules: RuleKey[];
    action?: ReactNode;
}

const placeOf: Record<string, Place> = {
    sealed: 'agent',
    plan: 'agent',
    tests: 'agent',
    agent: 'agent',
    scope: 'gate',
    verified: 'checks',
    approved: 'you',
    delivered: 'host',
    merged: 'host',
    finished: 'you',
};

/** What each step will do, for one the run hasn't reached. */
const ahead: Record<string, [string, string]> = {
    plan: ['Then the lead plans', 'It reads the sealed copy and says which agent does what. It changes nothing.'],
    tests: [
        'Then one agent writes the tests',
        'It reads the task and the sealed copy, and can write nothing but tests. There is no code for them yet.',
    ],
    agent: ['Then the agent works', 'It gets the sealed copy and the task. It never sees the real code.'],
    scope: [
        'Then the gate compares every file',
        'Tollgate looks at what changed itself. A change to a protected file stops there.',
    ],
    verified: [
        'Then your checks run in a clean room',
        'A fresh sandbox the agent never touched runs them on the exact change.',
    ],
    approved: ['Then someone decides', 'They approve the exact change, send it back with notes, or decline it.'],
    delivered: ['Then it is delivered', 'Tollgate checks every hash one last time and delivers what was approved.'],
    merged: ['Then it is merged', 'That happens on the code host. Tollgate asks there every 15 minutes.'],
    finished: ['Then the run ends', 'Nothing is delivered from a run like this. You read what it found.'],
};

const count = (value: number, one: string, more = `${one}s`) => `${value} ${value === 1 ? one : more}`;

/** The last entry of `kind` in the journal, as the server wrote it. */
function entry(events: RunEvent[], kind: string): Record<string, unknown> {
    const found = events.filter((event) => event.kind === kind).pop();
    return found ? (JSON.parse(found.payload) as Record<string, unknown>) : {};
}

/** The change's size, from the lines its patch adds and removes. */
export function lines(patch: string | null): { added: number; removed: number } | null {
    if (patch === null) return null;
    const files = readPatch(patch);
    return {
        added: files.reduce((sum, file) => sum + file.added, 0),
        removed: files.reduce((sum, file) => sum + file.removed, 0),
    };
}

const button =
    'flex min-h-10 flex-1 items-center justify-center rounded-lg bg-sign px-3 py-2 text-center text-sm font-medium text-white hover:bg-sign-deep';

/** The first few of a list as lines of a note, and how many more there are. */
function rows<T>(items: T[], row: (item: T) => NoteRow): NoteRow[] {
    const shown = items.slice(0, items.length > 4 ? 3 : 4).map(row);
    if (items.length > shown.length) shown.push({ text: `${items.length - shown.length} more`, mark: 'busy' });
    return shown;
}

const tail = (path: string) => (path.length > 26 ? `…${path.slice(-25)}` : path);

export function tell(step: RunStep, told: Told, patch: string | null): Story {
    const { run } = told;
    const base = {
        at: placeOf[step.key] ?? 'agent',
        facts: [] as [string, ReactNode][],
        moving: [] as Movement[],
        rules: [] as RuleKey[],
    };
    if (step.state === 'waiting') {
        const [title, text] =
            told.team && step.key === 'agent'
                ? told.team.led
                    ? ['Then the agents work', 'Each gets a sealed copy of its own, and can change only its part.']
                    : ['Then another agent writes the code', 'It finds the tests in its copy, and can’t change them.']
                : run.team_run_id !== null && step.key === 'finished'
                  ? ['Then its part is joined', 'Tollgate puts it together with what the other agents made.']
                  : (ahead[step.key] ?? [step.label, '']);
        const over = told.steps.some((other) => other.state === 'failed');
        return { ...base, title, text, tag: over ? 'Not reached' : 'Not yet', tone: 'now' };
    }
    const failed = step.state === 'failed';
    const now = step.state === 'current';
    const said = {
        ...base,
        tag: failed ? 'Stopped' : now ? 'Now' : 'Done',
        tone: (failed ? 'bad' : now ? 'now' : 'done') as Tone,
    };
    const why = run.failure ?? 'The run’s journal says more, further down this page.';
    if (failed && run.status === 'stopped') {
        return {
            ...said,
            title: 'A person stopped the run',
            text: `${why} Its agent was ended and nothing was delivered.`,
        };
    }

    switch (step.key) {
        case 'sealed':
            return { ...said, ...sealed(told, now, failed, why) };
        case 'plan':
            return { ...said, ...planning(told, told.team, now, failed, why) };
        case 'tests':
            return { ...said, ...testing(told, now, failed, why) };
        case 'agent':
            return {
                ...said,
                ...(told.team ? together(told, told.team, now, failed, why) : atWork(step, told, now, failed, why)),
            };
        case 'scope':
            return { ...said, ...gate(told, patch, now, failed) };
        case 'verified':
            return { ...said, ...checks(told, now, failed, why) };
        case 'approved':
            return now && run.status === 'running'
                ? { ...said, ...reviewers(told) }
                : { ...said, ...decision(step, told, now, failed, why) };
        case 'delivered':
            return { ...said, ...delivery(told, now, failed, why) };
        case 'merged':
            return { ...said, ...merge(told, now, failed) };
        default:
            return { ...said, ...ended(run, now) };
    }
}

type Part = Partial<Story> & Pick<Story, 'title' | 'text'>;

function sealed({ run, events }: Told, now: boolean, failed: boolean, why: string): Part {
    const files = entry(events, 'sealed').files;
    const queued = now && run.status === 'queued';
    return {
        title: failed
            ? 'The code couldn’t be sealed'
            : queued
              ? 'Waiting to start'
              : now
                ? 'Sealing your code'
                : 'Your code is sealed',
        text: failed
            ? why
            : queued
              ? 'It starts as soon as Tollgate is free to run it.'
              : 'Tollgate copies the exact commit and locks the copy with a hash. The agent works on that copy, never on your real code.',
        facts: [
            [
                'Commit',
                <>
                    <Hash value={run.base_commit} length={7} /> on {run.base_ref}
                </>,
            ],
            ...(typeof files === 'number' ? [['Files', `${files}, sealed`] as [string, ReactNode]] : []),
            ...(run.submodules?.length
                ? [
                      [
                          'Left out',
                          <details key="links">
                              <summary className="cursor-pointer">
                                  {run.submodules.length === 1
                                      ? '1 link to another repository'
                                      : `${run.submodules.length} links to other repositories`}
                              </summary>
                              <LinkPaths paths={run.submodules} />
                          </details>,
                      ] as [string, ReactNode],
                  ]
                : []),
        ],
        moving: failed ? [] : [{ way: 'seal', kind: 'copy' }],
    };
}

/** Leads to where the page says more of the person's own Claude Code. */
const below = (says: string) => (
    <a href="#own-computer" className={button}>
        {says}
    </a>
);
const command = below('Show the command');

/** What a run on someone's own computer needs from them, unless Claude Code is open there. */
function waitsForThem({ run, ownComputer, requester, team }: Told): Part | null {
    if (!ownComputer || ownComputer.opened) return null;
    const { yours, begun, claude } = ownComputer;
    const reports = run.mode === 'analyze';
    if (!yours) {
        return {
            tag: 'Waiting',
            tone: 'you',
            title: `Waiting for ${requester.name}`,
            text: 'It runs on their own computer and Claude plan, once they start it.',
            action: below('See what it waits for'),
        };
    }
    const part = { tag: 'Your turn', tone: 'you' as Tone };
    if (claude?.stopped) return { ...part, ...whyItStopped(claude.stopped, reports), action: below('See what to do') };
    const here = startsHere(claude);
    if (begun) {
        const again = reports ? 'Start it again' : 'Go on';
        return {
            ...part,
            ...closed(here, reports),
            action: here ? <StartClaude runId={run.id} says={again} /> : command,
        };
    }
    // Nobody asked for this one, and the panel below has the ticket's text above its button.
    if (here && run.by_itself === 'marked_ticket') {
        return {
            ...part,
            title: 'Read the ticket first',
            text: 'A marked ticket became this run. Once you have read it, start Claude Code there.',
            action: below('Read the ticket'),
        };
    }
    const led = team?.led ?? false;
    if (here) {
        return {
            ...part,
            title: led ? 'Start your team' : 'Start Claude Code',
            text: led
                ? 'One agent plans who does what, and the others work at the same time, on your own Claude plan.'
                : team
                  ? 'One agent writes the tests, and then another the code, on your own Claude plan.'
                  : `It ${reports ? 'only reads its' : 'works in its'} own copy of the project, on your own Claude plan. Watch it here, or close this page.`,
            action: <StartClaude runId={run.id} />,
        };
    }
    return {
        ...part,
        title: led ? 'Start your team in a terminal' : 'Open Claude Code to start',
        text: led
            ? 'One command plans, runs every agent and hands the change over, on your own Claude plan.'
            : team
              ? 'One command has the tests written, and then opens Claude Code for the code, on your own Claude plan.'
              : reports
                ? 'One command has it read a sealed copy of the project on your computer. Its report comes here.'
                : 'One command opens it on your computer, with the task and a sealed copy of the project.',
        action: command,
    };
}

/** The lead's plan: being made, waiting for whoever starts it, or started. */
function planning(told: Told, team: Team | null, now: boolean, failed: boolean, why: string): Part {
    const { run, requester } = told;
    const count = team?.plan?.parts.length ?? 0;
    const facts: [string, ReactNode][] = count > 0 ? [['Agents', `${count} of at most ${team?.most ?? count}`]] : [];
    if (failed) return { facts, title: 'It stopped before a plan started', text: why };
    if (run.status === 'awaiting_plan') {
        return {
            facts,
            tag: team?.can_start ? 'Waiting for you' : 'Waiting',
            tone: 'you',
            title: team?.can_start ? 'Read the plan and start it' : `Waiting for ${requester.name}`,
            text: 'The plan says who does what, never what is allowed. Starting it approves no code.',
            action: (
                <a href="#team" className={button}>
                    {team?.can_start ? 'Read the plan' : 'See the plan'}
                </a>
            ),
        };
    }
    const theirs = now ? waitsForThem(told) : null;
    if (theirs) return { facts, ...theirs };
    return {
        facts,
        title: now
            ? 'The lead reads the code and plans'
            : count === 1
              ? 'One agent got the whole task'
              : 'The plan was started',
        text: now
            ? 'It says which agent does what, and which files each may change. It changes nothing itself.'
            : 'Every agent is held to its own part, and all of them to your rules.',
        moving: now && run.route !== null ? [{ way: 'talk', kind: 'talk', both: true }] : [],
    };
}

/** The test writer at work, or what became of its tests without the code. */
function testing(told: Told, now: boolean, failed: boolean, why: string): Part {
    const { run, team } = told;
    const writer = team?.plan?.parts.find((part) => part.tests);
    const kept = writer?.state === 'kept';
    const own = run.agent === OWN_COMPUTER;
    const theirs = now ? waitsForThem(told) : null;
    const tried = team?.tests ?? null;
    const found = tried ? proofs(tried, run.report) : [];
    return {
        facts: writer?.files ? [['Tests', count(writer.files, 'file')]] : [],
        title: failed
            ? 'The test writer didn’t finish'
            : now
              ? 'One agent writes the tests'
              : kept
                ? 'The tests stay as they were'
                : 'The tests are written, and locked',
        text: failed
            ? why
            : now
              ? 'It can write nothing but tests, and there is no code for them yet.'
              : kept
                ? 'The last attempt’s tests hold for this one too, so only the code is worked on again.'
                : tried
                  ? `Whoever writes the code can’t change them. ${verdict(tried, found).title}.`
                  : 'Whoever writes the code can’t change them.',
        moving: !failed && (own || run.route !== null) ? [{ way: 'talk', kind: 'talk', both: true }] : [],
        note:
            found.length > 0 && !now
                ? {
                      title: 'Without the code',
                      rows: rows(found, (proof) => ({ text: `${tail(proof.name)} fails`, mark: 'no' })),
                  }
                : undefined,
        rules: failed ? [] : ['protected'],
        action: (
            <a href="#team" className={button}>
                See the tests and the code
            </a>
        ),
        ...theirs,
    };
}

/** The agents of a team at work, each on its part. */
function together(told: Told, team: Team, now: boolean, failed: boolean, why: string): Part {
    const { run } = told;
    const theirs = now ? waitsForThem(told) : null;
    const parts = team.plan?.parts ?? [];
    const done = parts.filter((part) => isDone(part.state)).length;
    const own = run.agent === OWN_COMPUTER;
    const alone = parts.length === 1;
    return {
        facts: [
            ['Parts done', `${done} of ${parts.length}`],
            ...(team.spent_cents > 0 ? [['Spent together', dollars(team.spent_cents)] as [string, ReactNode]] : []),
        ],
        title: failed
            ? 'One part didn’t work out'
            : now
              ? !team.led
                  ? 'Another agent writes the code'
                  : alone
                    ? 'The agent is working'
                    : `${count(parts.length, 'agent')} share the task`
              : alone
                ? 'The agent handed its work over'
                : team.led
                  ? 'The parts became one change'
                  : 'The tests and the code became one change',
        text: failed
            ? why
            : now
              ? team.led
                  ? 'Each works in a sealed copy of its own and can change only its part.'
                  : 'It has the tests in its copy, has to make them pass, and can’t change them.'
              : own
                ? 'They ran outside Tollgate’s sandbox, so Tollgate rebuilt every part on its own copy before joining them.'
                : 'Tollgate looked at the files of every part itself, and joined them.',
        moving: !failed && (own || run.route !== null) ? [{ way: 'talk', kind: 'talk', both: true }] : [],
        note:
            parts.length > 1
                ? {
                      title: 'Who does what',
                      rows: rows(parts, (part) => ({
                          text: tail(part.title),
                          mark: isDone(part.state) ? 'ok' : part.state === 'failed' ? 'no' : 'busy',
                      })),
                  }
                : undefined,
        // What an agent couldn't finish broke no rule.
        rules: failed ? [] : ['protected', 'limit'],
        action: (
            <a href="#team" className={button}>
                {team.led ? 'See who does what' : 'See the tests and the code'}
            </a>
        ),
        ...theirs,
    };
}

function atWork(step: RunStep, told: Told, now: boolean, failed: boolean, why: string): Part {
    const { run, events, gateway, ownComputer, requester } = told;
    const name = agentName(run.agent);
    const own = run.agent === OWN_COMPUTER;
    const facts: [string, ReactNode][] = [];
    const working = ownComputer?.claude?.at_work;
    const agents = working?.agents.filter((agent) => agent.run === run.id) ?? [];
    const since = working?.since ?? told.steps.find((other) => other.key === 'sealed')?.at;
    const took = entry(events, 'agent.finished').duration_ms;
    if (now && since) facts.push([own && !working ? 'Waiting for' : 'Working for', lasting(since)]);
    if (now && agents.length > 0) {
        facts.push(['Now', doesNow(agents[0])]);
        const far = soFar(agents[0]);
        if (far) facts.push(['So far', far]);
    }
    if (!now && typeof took === 'number' && took >= 1000) facts.push(['Worked for', inWords(Math.round(took / 1000))]);
    if (gateway.length > 0) {
        const used = gateway.reduce((sum, call) => sum + (call.input_tokens ?? 0) + (call.output_tokens ?? 0), 0);
        facts.push([
            'Calls to its model',
            gateway.length >= told.mostCalls ? `${told.mostCalls} or more` : gateway.length,
        ]);
        if (used > 0) facts.push(['Tokens', tokens(used)]);
    }
    if (told.week && told.week.used_percent !== null)
        facts.push(['Your Claude week', `${told.week.used_percent}% used`]);

    const talks = own ? (ownComputer?.opened ?? !now) : run.route !== null || gateway.length > 0;
    const part = {
        facts,
        moving: talks && !failed ? [{ way: 'talk', kind: 'talk', both: true } as Movement] : [],
        rules: ['protected', 'limit'] as RuleKey[],
    };
    if (failed) return { ...part, title: `${name} stopped`, text: why };
    if (own && now) {
        const waits = waitsForThem(told);
        if (waits) return { ...part, ...waits };
        const yours = ownComputer?.yours ?? requester.you;
        const page = working?.by === 'page';
        const reports = run.mode === 'analyze';
        return {
            ...part,
            ...(page || reports ? {} : { tag: yours ? 'Your turn' : 'Waiting', tone: 'you' as Tone }),
            title: page
                ? working.stopping
                    ? 'Claude Code is stopping'
                    : titleOf(agents, reports)
                : `Claude Code ${reports ? 'reads the code' : 'is open'} on ${yours ? 'your' : `${requester.name}’s`} computer`,
            text: page
                ? `It ${reports ? 'only reads its' : 'works in its'} own copy of the project. You can watch it here, or close this page.`
                : `Tollgate hears from it again when ${reports ? 'its report is there' : 'the change is handed over'}.`,
            action: page ? below('Watch what it does') : ownComputer ? below('See how to go on') : undefined,
        };
    }
    if (now) {
        return {
            ...part,
            title: `${name} is working`,
            text: `It ${run.mode === 'analyze' ? 'only reads' : 'edits'} the copy inside its sandbox${
                talks ? ', and reaches its model only through Tollgate’s gateway' : ''
            }.`,
        };
    }
    return {
        ...part,
        title: `${name} handed its work over`,
        text:
            own && run.mode === 'analyze'
                ? 'It ran outside Tollgate’s sandbox, so Tollgate looks itself whether any file changed.'
                : own
                  ? 'It ran outside Tollgate’s sandbox, so Tollgate rebuilds the change on its own copy and trusts nothing else.'
                  : 'What it says about its work counts for nothing here. Tollgate looks at the files itself.',
    };
}

function gate({ run }: Told, patch: string | null, now: boolean, failed: boolean): Part {
    const changes = run.changes ?? [];
    const broken = run.violations ?? [];
    const size = lines(patch);
    const facts: [string, ReactNode][] = [];
    if (!now) {
        facts.push(['Changed', `${count(changes.length, 'file')}${size ? `, +${size.added} −${size.removed}` : ''}`]);
        facts.push(['Rules broken', broken.length === 0 ? 'none' : broken.length]);
    }
    const breaks = (path: string) => broken.some((violation) => violation.includes(path));
    // The files that broke a rule come first, so that they show.
    const listed = [...changes].sort((a, b) => Number(breaks(b.path)) - Number(breaks(a.path)));
    return {
        title: now ? 'The gate compares every file' : failed ? 'The gate stayed shut' : 'The gate opened',
        text: now
            ? 'Tollgate looks at what changed itself. It doesn’t take the agent’s word for it.'
            : failed
              ? 'The change breaks your rules, so it stops here. Nobody has to review it, and nothing reached your code.'
              : changes.length === 0
                ? 'The agent changed nothing.'
                : 'Every changed file is one your rules allow.',
        facts,
        moving: failed ? [] : [{ way: 'patch', kind: 'change' }],
        note:
            listed.length > 0
                ? {
                      title: 'What changed',
                      rows: rows(listed, (change) => ({
                          text: tail(change.path),
                          mark: breaks(change.path) ? 'no' : 'ok',
                      })),
                  }
                : undefined,
        rules: gateRules(run, broken),
    };
}

/** The rules the gate looks at or, once it stayed shut, those the change broke. */
function gateRules({ submodules }: AgentRun, broken: string[]): RuleKey[] {
    const links = submodules ?? [];
    if (links.length === 0) return ['protected'];
    if (broken.length === 0) return ['protected', 'links'];
    const linked = broken.filter(
        (violation) => links.some((path) => violation.includes(path)) || violation.startsWith('.gitmodules '),
    );
    return [
        ...(linked.length < broken.length ? ['protected' as const] : []),
        ...(linked.length > 0 ? ['links' as const] : []),
    ];
}

function checks({ run, loopRules, checking }: Told, now: boolean, failed: boolean, why: string): Part {
    if (now && checking) return underWay(checking);
    const ran = run.report?.checks ?? [];
    const names = loopRules?.checks ?? [];
    return {
        title: now ? 'Your checks run in a clean room' : failed ? 'The checks didn’t pass' : 'Your checks passed',
        text: failed
            ? `${why} Nobody is asked to approve it.`
            : 'A fresh sandbox the agent never touched runs them on the exact change.',
        facts: ran
            .slice(0, 5)
            .map((check) => [
                check.name,
                check.passed ? `passed in ${(check.duration_ms / 1000).toFixed(1)} s` : 'failed',
            ]),
        moving: [{ way: 'through', kind: 'change' }],
        note:
            ran.length + names.length > 0
                ? {
                      title: 'Checks you asked for',
                      rows:
                          ran.length > 0
                              ? rows(ran, (check) => ({ text: tail(check.name), mark: check.passed ? 'ok' : 'no' }))
                              : rows(names, (name) => ({ text: tail(name), mark: 'busy' })),
                  }
                : undefined,
        rules: ['checks'],
    };
}

function underWay(checking: Checking): Part {
    // Those that are done make room for the ones that are not.
    const from = checking.checks.length > 4 ? Math.min(Math.max(checking.done - 1, 0), checking.checks.length - 4) : 0;
    return {
        title: 'Your checks run in a clean room',
        text: 'A fresh sandbox the agent never touched runs them on the exact change.',
        facts: [
            ['Time', left(checking)],
            ...checking.checks.slice(from, from + 4).map((check): Fact => [check.name, time(check)]),
        ],
        moving: [{ way: 'through', kind: 'change' }],
        note: {
            title: 'Checks you asked for',
            rows: rows(checking.checks.slice(from), ({ name, state }) => ({
                text: tail(name),
                mark: state === 'passed' ? 'ok' : state === 'failed' ? 'no' : 'busy',
                now: state === 'running' && checking.silent_seconds === null,
            })),
        },
        rules: ['checks'],
    };
}

function reviewers({ loopRules, events, checksSecurity }: Told): Part {
    const names = loopRules?.reviewers ?? [];
    const finished = events
        .filter((event) => event.kind === 'reviewed')
        .map((event) => (JSON.parse(event.payload) as { reviewer?: string }).reviewer);
    // Who checks the security comes after the last reviewer, and the guide's writer at the end.
    if (finished.length >= names.length && checksSecurity) {
        return {
            at: 'checks',
            title: 'An agent checks its security',
            text: 'The checks passed. It goes through each point of the security lists. What is open needs a look from whoever approves.',
            facts: [],
            moving: [{ way: 'through', kind: 'change' }],
        };
    }
    if (finished.length >= names.length) {
        return {
            at: 'checks',
            title: 'An agent explains the change',
            text: 'The checks passed. Its guide helps you read the change, and counts for nothing in the approval.',
            facts: [],
            moving: [{ way: 'through', kind: 'change' }],
        };
    }
    return {
        at: 'checks',
        title: 'AI reviewers read the change',
        text: 'The checks passed. What the reviewers find can ask for more approvals, never for fewer.',
        facts: [['Finished', `${finished.length} of ${Math.max(names.length, finished.length)}`]],
        moving: [{ way: 'through', kind: 'change' }],
        note:
            names.length > 0
                ? {
                      title: 'Reviewers',
                      rows: rows(names, (name) => ({
                          text: tail(name),
                          mark: finished.includes(name) ? 'ok' : 'busy',
                      })),
                  }
                : undefined,
        rules: ['reviewers'],
    };
}

function decision(step: RunStep, told: Told, now: boolean, failed: boolean, why: string): Part {
    const { run, approvals, approvers, next } = told;
    const facts: [string, ReactNode][] = [];
    const since = told.steps.find((other) => other.key === 'verified')?.at;
    const risk = run.review?.risk;
    if (now && since) facts.push(['Waiting for', lasting(since)]);
    if (approvals && !failed) facts.push(['Approvals', `${approvals.have} of ${approvals.need}`]);
    if (approvers.length > 0) facts.push(['Approved by', approvers.join(', ')]);
    if (risk) facts.push(['Risk', `${risk.tier}, ${risk.score} points`]);
    const part = {
        facts,
        moving: [{ way: 'result', kind: 'result' } as Movement],
        rules: ['approval'] as RuleKey[],
    };
    if (run.status === 'sent_back' && failed) {
        return {
            ...part,
            tag: 'Sent back',
            tone: 'you',
            title: 'Sent back with notes',
            text: `The notes go to the agent with the same sealed source. ${next ? `Attempt ${next.number}` : 'The next attempt'} goes through every step again.`,
            moving: [{ way: 'back', kind: 'note' }],
            rules: ['attempts'],
            action: next ? (
                <Link href={`/runs/${next.id}`} className={button}>
                    Go to attempt {next.number}
                </Link>
            ) : undefined,
        };
    }
    if (failed) {
        const declined = run.status === 'declined';
        return {
            ...part,
            tag: declined ? 'Declined' : 'Stopped',
            title: declined ? 'The change was declined' : 'It stopped before a decision',
            text: declined ? `${told.declinedFor ? `“${told.declinedFor}” ` : ''}Nothing was delivered.` : why,
            moving: [],
        };
    }
    if (!now) {
        return {
            ...part,
            title: 'Approved',
            text: 'The approval fits only this exact change. If one byte were different later, nothing would be delivered.',
        };
    }
    const decide = (
        <a href={told.canApprove ? '#changes' : '#approve'} className={button}>
            {told.canApprove ? 'Read it and decide' : 'See what it needs'}
        </a>
    );
    if (told.canApprove) {
        return {
            ...part,
            tag: 'Waiting for you',
            tone: 'you',
            title: 'It’s your turn',
            text: 'Nothing moves until you decide. Approve this exact change, send it back with notes, or decline it.',
            action: decide,
        };
    }
    return {
        ...part,
        tag: 'Waiting',
        tone: 'you',
        title: told.approvedByYou ? 'You approved it' : 'It waits for an approval',
        text: told.approvedByYou
            ? 'The rules ask for more people, so it waits for them.'
            : 'Someone the rules allow has to approve it, send it back or decline it.',
        action: decide,
    };
}

function delivery({ run, project, requester, home: found }: Told, now: boolean, failed: boolean, why: string): Part {
    const home = project.code_host === 'local';
    if (found && found.steps.length > 0) return inFolder(found, requester.you);
    return {
        title: now
            ? 'On its way out'
            : failed
              ? 'The delivery was refused'
              : home
                ? 'Ready for your folder'
                : run.delivery?.ready
                  ? 'Delivered as a pull request'
                  : 'Delivered as a draft',
        text: now
            ? 'Tollgate checks every hash one last time, then delivers exactly what was approved.'
            : failed
              ? why
              : home
                ? 'One command puts exactly what was approved on a new branch there.'
                : 'Exactly the approved change, on a branch of its own, with signed evidence of how it got there.',
        facts: run.delivery
            ? [
                  ['Branch', <code className="font-mono text-xs">{run.delivery.branch}</code>],
                  ['Commit', <Hash value={run.delivery.commit} length={7} />],
              ]
            : home && !now && !failed
              ? [['Branch', <code className="font-mono text-xs">tollgate/run-{run.id}</code>]]
              : [],
        moving: failed ? [] : [{ way: 'ship', kind: 'change' }],
        action:
            home && !now && !failed ? (
                <a href="#take-home" className={button}>
                    Show the command
                </a>
            ) : (
                opened(run)
            ),
    };
}

/** An approved change on its way through its owner's folder. */
function inFolder(home: Home, mine: boolean): Part {
    const next = current(home);
    return {
        title: headline(home, mine),
        text: next === null ? 'It went all the way. Nothing is left to do.' : explain(home, next),
        facts: [['Branch', <code className="font-mono text-xs break-all">{home.branch}</code>]],
        moving: isHome(home) ? [] : [{ way: 'ship', kind: 'change' }],
        action: (
            <a href="#take-home" className={button}>
                {next === null ? 'See the way it went' : 'Show what is left'}
            </a>
        ),
    };
}

const opened = (run: AgentRun) =>
    run.delivery ? (
        <a href={run.delivery.url} target="_blank" rel="noreferrer" className={button}>
            Open {run.delivery.number === null ? 'the request' : `#${run.delivery.number}`} on{' '}
            {hostNames[run.delivery.provider]}
        </a>
    ) : undefined;

const fates = {
    kept: 'still there',
    reworked: 'changed since',
    reverted: 'taken out again',
} as const;

function merge({ run }: Told, now: boolean, failed: boolean): Part {
    const host = run.delivery ? hostNames[run.delivery.provider] : 'the code host';
    return {
        tag: failed ? 'Closed' : now ? 'Open' : 'Done',
        title: now ? 'Open for review' : failed ? 'Closed without merging' : 'Merged',
        text: now
            ? `It is merged on ${host}, not here. Tollgate asks there every 15 minutes.`
            : failed
              ? `It was closed on ${host}. Nothing reached the branch.`
              : run.audit
                ? 'Two weeks after the merge, Tollgate looked whether the change lasted.'
                : 'Two weeks after the merge, Tollgate looks whether the change lasted.',
        facts: [
            ...(run.outcome
                ? [
                      [
                          { merged: 'Merged', closed: 'Closed', updated: 'Updated' }[run.outcome.state],
                          new Date(run.outcome.at).toLocaleDateString([], { dateStyle: 'medium' }),
                      ] as [string, ReactNode],
                  ]
                : []),
            ...(run.audit ? [['Two weeks later', fates[run.audit.fate]] as [string, ReactNode]] : []),
        ],
        action: opened(run),
    };
}

function ended(run: AgentRun, now: boolean): Part {
    const analysis = run.mode === 'analyze';
    if (run.team_run_id !== null) {
        return {
            at: 'gate',
            title: now ? 'Handing its part over' : 'Its part is ready to join',
            text: 'Tollgate puts it together with what the other agents made. The checks and the approval are for the whole change.',
        };
    }
    return {
        title: now ? 'Finishing' : analysis ? 'The report is ready' : 'The change is ready to read',
        text: analysis
            ? 'The agent read the code and changed nothing. Tick in its report what the next run should fix.'
            : 'A run in assist mode ends here. The change is checked, and nothing is delivered.',
        moving: [{ way: analysis ? 'read' : 'result', kind: 'result' }],
        action:
            analysis && !now && run.findings ? (
                <a href="#report" className={button}>
                    Read the report
                </a>
            ) : undefined,
    };
}
