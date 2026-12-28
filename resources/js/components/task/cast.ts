import type { ChangeReader, RunEvent, StepState, TeamPart } from '../../types';
import { agentShort } from '../agents';
import { inWords, lasting } from '../map/LoopScene';
import type { Told } from '../map/story';
import { type Working, doesNow, soFar } from '../ownComputer/words';
import { verdict } from '../proof/words';
import { OWN_COMPUTER } from '../rules/summary';
import { standing } from '../security/types';
import { stepsOf } from '../teams/plan';

/** What an agent is there for. */
export type Role = 'lead' | 'tests' | 'coder' | 'reviewer' | 'security' | 'guide' | 'proof';

/** How an agent stands. `kept` stands for an earlier attempt's work, and `nothing` for no answer. */
export type State = 'ahead' | 'waiting' | 'working' | 'done' | 'kept' | 'failed' | 'stopped' | 'nothing';

/** One of the agents that work on a task, as its run has them. */
export interface Member {
    /** Which one it is, such as `part:2`, by its place in the plan. */
    key: string;
    role: Role;
    /** What it is called on the road. */
    name: string;
    agent: string;
    state: State;
    /** Its part of the plan, when several write the change. */
    part: TeamPart | null;
    /** How long it worked, in milliseconds. */
    took: number | null;
    /** How much a reviewer found. */
    found: number | null;
    /** Why it has no answer, or why it stopped. */
    why: string | null;
}

/** The agents that work on one task. */
export interface Cast {
    lead: Member | null;
    /** Who writes the change. Those of one crew work at the same time, and the next one after them. */
    crews: Member[][];
    /** Who reads the change once its checks passed, one after the other. */
    readers: Member[];
}

export const everyone = ({ lead, crews, readers }: Cast): Member[] => [
    ...(lead ? [lead] : []),
    ...crews.flat(),
    ...readers,
];

export const testWriter = (cast: Cast) => cast.crews.flat().find((member) => member.role === 'tests');

/** Those who read the change. Whoever shows the bug never sees it, and nothing waits for them. */
export const reading = (cast: Cast) => cast.readers.filter((member) => member.role !== 'proof');

/** Whoever goes on with the code after an attempt that didn't pass. */
export const firstCoder = (cast: Cast) => cast.crews.flat().find((member) => member.role === 'coder');

const partStates: Record<TeamPart['state'], State> = {
    later: 'ahead',
    waiting: 'waiting',
    working: 'working',
    done: 'done',
    kept: 'kept',
    failed: 'failed',
    stopped: 'stopped',
};

const nobody = { part: null, took: null, found: null, why: null };

export function castOf(told: Told): Cast {
    const { team } = told;
    const parts = team?.plan?.parts ?? [];
    const crews = team
        ? stepsOf(parts).map((places) => places.map((place) => writer(told, parts[place], place)))
        : [[alone(told)]];
    return { lead: team?.led ? lead(told) : null, crews, readers: readersOf(told) };
}

const stepOf = ({ steps }: Told, key: string): StepState | null =>
    steps.find((step) => step.key === key)?.state ?? null;

/** How the agent of a step of its own stands. */
function atStep(told: Told, key: string): State {
    const { run, ownComputer } = told;
    switch (stepOf(told, key)) {
        case 'done':
            return 'done';
        case 'current':
            return ownComputer && !ownComputer.opened ? 'waiting' : 'working';
        case 'failed':
            return run.status === 'stopped' ? 'stopped' : 'failed';
        default:
            return 'ahead';
    }
}

function alone(told: Told): Member {
    const { run, events } = told;
    const state = atStep(told, 'agent');
    return {
        ...nobody,
        key: 'agent',
        role: 'coder',
        name: agentShort(run.agent),
        agent: run.agent,
        state,
        took: number(last(events, 'agent.finished')?.duration_ms),
        why: state === 'failed' ? run.failure : null,
    };
}

function lead(told: Told): Member {
    const { run, team } = told;
    // Without an answer of its own, the plan is one a person wrote.
    const answered = team?.failure ? 'nothing' : team?.plan ? 'done' : null;
    const state = answered ?? atStep(told, 'plan');
    return {
        ...nobody,
        key: 'lead',
        role: 'lead',
        name: 'Lead',
        agent: run.agent,
        state,
        why: team?.failure ?? (state === 'failed' ? run.failure : null),
    };
}

function writer({ run, ownComputer }: Told, part: TeamPart, place: number): Member {
    // Whoever has it on their own computer can leave it, and then nobody is at work on it.
    const left = part.state === 'working' && ownComputer !== null && !ownComputer.opened;
    return {
        ...nobody,
        key: `part:${place}`,
        role: part.tests ? 'tests' : 'coder',
        name: part.tests ? 'Test writer' : part.title,
        agent: run.agent,
        state: left ? 'waiting' : partStates[part.state],
        part,
        took: part.since && part.until ? Date.parse(part.until) - Date.parse(part.since) : null,
        why: part.failure,
    };
}

/** The journal's last entry of a kind, or the last one that is `about` something. */
function last(events: RunEvent[], kind: string, about?: (entry: Entry) => boolean): Entry | null {
    const entries = events.filter((event) => event.kind === kind).map((event) => JSON.parse(event.payload) as Entry);
    return entries.filter((entry) => !about || about(entry)).pop() ?? null;
}

type Entry = Record<string, unknown>;
const number = (value: unknown) => (typeof value === 'number' ? value : null);
const words = (value: unknown) => (typeof value === 'string' ? value : null);

function readersOf(told: Told): Member[] {
    const { run, loopRules, events, security, guide, proof } = told;
    const reads = run.mode === 'build' && run.team_run_id === null;
    // The rules name these for every change. A person can ask for the others.
    const named = reads ? (loopRules?.readers ?? []) : [];
    const agentOf = (does: ChangeReader['does']) => named.find((one) => one.does === does)?.agent;
    const found: Member[] = named
        .filter((one) => one.does === 'review')
        .map(({ name, agent }) => {
            const answer = last(events, 'reviewed', (entry) => entry.reviewer === name);
            return {
                ...nobody,
                key: `reader:${name}`,
                role: 'reviewer',
                name: name ? name[0].toUpperCase() + name.slice(1) : 'Reviewer',
                agent,
                state: !answer ? 'ahead' : answer.no_verdict ? 'nothing' : 'done',
                took: number(answer?.duration_ms),
                found: number(answer?.findings),
                why: words(answer?.no_verdict),
            };
        });
    const checker = agentOf('security');
    if (security?.check || (security && checker)) {
        found.push({
            ...nobody,
            key: 'security',
            role: 'security',
            name: 'Security check',
            agent: security.check?.by ?? checker ?? OWN_COMPUTER,
            state: !security.check ? 'ahead' : security.check.why_not ? 'nothing' : 'done',
            took: number(last(events, 'security.checked')?.duration_ms),
            why: security.check?.why_not ?? null,
        });
    }
    const explains = agentOf('guide');
    if (guide?.guide || guide?.why_not || explains) {
        found.push({
            ...nobody,
            key: 'guide',
            role: 'guide',
            name: 'Guide writer',
            agent: guide?.by ?? explains ?? OWN_COMPUTER,
            state: guide?.guide ? 'done' : guide?.why_not ? 'nothing' : 'ahead',
            took: number(last(events, 'guided')?.duration_ms),
            why: guide?.guide ? null : (guide?.why_not ?? null),
        });
    }
    if (proof?.making || proof?.stands) {
        found.push({
            ...nobody,
            key: 'proof',
            role: 'proof',
            name: 'Proof writer',
            agent: proof.stands?.by ?? OWN_COMPUTER,
            state: proof.making ? 'working' : proof.stands?.no_proof ? 'nothing' : 'done',
            why: proof.stands?.no_proof ?? null,
        });
    }
    if (run.status !== 'running' || stepOf(told, 'approved') !== 'current') return found;
    // They take turns, so whoever is first without an answer is at it.
    const next = found.find((member) => member.state === 'ahead');
    return found.map((member) =>
        member.state === 'ahead' ? { ...member, state: member === next ? 'working' : 'waiting' } : member,
    );
}

/** The Claude Code that works as this agent on its person's own computer, where the page hears of it. */
function claudeOf({ role, part }: Member, { run, ownComputer }: Told): Working | undefined {
    const agents = ownComputer?.claude?.at_work?.agents ?? [];
    return agents.find((agent) => (role === 'lead' ? agent.plans : agent.run === (part?.run ?? run.id)));
}

/** Something a card says of an agent: the paths it names, and then what there is to say of it. */
export interface Row {
    label: string;
    paths: string[];
    items: string[];
}

/** What one agent has to do with the task: what it got, what it may change and what it gave back. */
export interface Card {
    /** What it is there for. */
    does: string;
    /** How it stands, in a few words. */
    says: string;
    rows: Row[];
    /** What it was asked beyond the task, and what it said at the end, word for word. */
    asked: string | null;
    said: string | null;
    link: { href: string; says: string } | null;
}

const does: Record<Role, string> = {
    lead: 'Plans who does what',
    tests: 'Writes the tests before there is any code',
    coder: 'Writes the code',
    reviewer: 'Reads the change and says what is wrong',
    security: 'Holds the change against your security lists',
    guide: 'Explains the change to whoever reads it',
    proof: 'Shows the bug on the old code and on the new',
};

const count = (value: number, one: string, more = `${one}s`) => `${value} ${value === 1 ? one : more}`;
const listed = (names: string[]) =>
    names.length < 2 ? (names[0] ?? '') : `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`;

/** Whether nothing more comes of a task: whoever wasn't there yet won't be. */
export const isOver = ({ steps }: Told) => steps.some((step) => step.state === 'failed');

/** How an agent stands, in a few words, while the task goes on or once it is `over`. */
export function says({ role, state, took, part }: Member, over = false): string {
    switch (state) {
        case 'ahead':
            return over ? 'Not reached' : 'Not yet';
        case 'waiting':
            return 'Waits';
        case 'working':
            return part?.since && !part.until ? `At work for ${lasting(part.since)}` : 'At work';
        case 'done':
            return took !== null && took >= 1000 ? `Done in ${inWords(Math.round(took / 1000))}` : 'Done';
        case 'kept':
            return 'As it was last time';
        case 'failed':
            return 'Didn’t work out';
        case 'stopped':
            return 'Stopped';
        case 'nothing':
            return role === 'lead' ? 'Gave no plan' : 'Gave no answer';
    }
}

/** Whether an agent writes. The others only read. */
const writes = ({ role }: Member) => role === 'coder' || role === 'tests';

/** What the card of an agent says, while the task goes on or once it is `over`. */
export function cardOf(member: Member, told: Told, cast: Cast, over = isOver(told)): Card {
    const { part, state } = member;
    const row = (label: string, ...items: (string | false | null | undefined)[]): Row => ({
        label,
        paths: [],
        items: items.filter((item): item is string => !!item),
    });
    const wrong = state === 'nothing' || state === 'failed';
    const claude = state === 'working' ? claudeOf(member, told) : undefined;
    return {
        does: doesHere(member, told),
        says: says(member, over),
        rows: [
            row('Now', claude && doesNow(claude)),
            row('So far', claude && soFar(claude)),
            row(state === 'ahead' || state === 'waiting' ? 'Gets' : 'Got', ...got(member, told, cast)),
            { label: 'May change', ...mayChange(member, told, cast) },
            wrong ? row('Why', member.why) : row('Handed over', handedOver(member, told, cast)),
            row('Never sees', neverSees(member, told, cast)),
            row(
                'Where',
                member.agent !== OWN_COMPUTER
                    ? 'In a sandbox of its own, without internet.'
                    : writes(member)
                      ? 'On a person’s own computer. So Tollgate rebuilds its change itself, and trusts nothing else.'
                      : 'On a person’s own computer, with their own Claude plan.',
            ),
        ].filter((one) => one.paths.length + one.items.length > 0),
        asked: part && !part.tests ? part.task : null,
        said: part?.said ?? null,
        link: linkOf(member, told),
    };
}

/** What an agent is there for. On the page of one part of a task, that is its part. */
function doesHere({ role }: Member, { run, part: own }: Told): string {
    if (role !== 'coder') return does[role];
    if (own) return own.tests ? does.tests : 'Does its part of the task';
    return run.mode === 'analyze' ? 'Reads the code and says what it found' : does.coder;
}

/** How many paths a card names. It counts the others. */
const NAMED = 6;

/** What its part and the rules let an agent change. */
function mayChange(member: Member, told: Told, cast: Cast): Omit<Row, 'label'> {
    const { run, loopRules, part: own } = told;
    const only = (said: string) => ({ paths: [], items: [said] });
    if (!writes(member)) return only('Nothing.');
    if (run.mode === 'analyze') return only('Nothing. It only reads.');
    if (!member.part && !loopRules) return only('This run’s rules can’t be read any more, so nobody can say.');
    // A path needs a place in every list, and the last one is the closest to this agent.
    const limits = member.part
        ? [member.part.paths].filter((paths) => !paths.includes('**'))
        : (loopRules?.writable ?? null);
    if (limits === null) return only('Nothing. Your rules leave it no file to change.');
    const paths = limits[limits.length - 1] ?? [];
    const more = Math.max(0, paths.length - NAMED);
    const most = loopRules?.max_changed_files ?? null;
    const locked = !!own?.tested || !!testWriter(cast);
    return {
        paths: paths.slice(0, paths.length - more),
        items: [
            ...(more > 0 ? [`and ${more} more`] : []),
            member.role === 'tests' || own?.tests
                ? 'Nothing but tests.'
                : paths.length === 0
                  ? `Everything but ${locked ? 'the tests and ' : ''}the files your rules protect.`
                  : locked
                    ? 'None of the tests, and none that your rules protect.'
                    : 'None that your rules protect.',
            ...(limits.length > 1 ? ['Only what every level of your rules allows.'] : []),
            ...(most === null || member.part ? [] : [`At most ${count(most, 'file')}.`]),
        ],
    };
}

function got(member: Member, told: Told, cast: Cast): (string | false)[] {
    const { run, security, lessons, usedBy, team, part: own } = told;
    const lists = security?.topics ?? [];
    const again = run.attempt > 1;
    const earlier = again && !!run.notes && 'The notes on the attempt before.';
    switch (member.role) {
        case 'lead':
            return ['The task.', 'A sealed copy of the code.', !!team && `Your limit of ${count(team.most, 'agent')}.`];
        case 'tests':
            return ['The task.', earlier, 'A sealed copy of the code as it was.'];
        case 'coder': {
            if (own?.tests) return ['The task.', earlier, 'A sealed copy of the code as it was.'];
            if (own) {
                return [
                    'The whole task, and its own part of it.',
                    earlier,
                    'A sealed copy of the code so far.',
                    own.tested && 'The tests, locked.',
                ];
            }
            const mine = cast.crews.findIndex((crew) => crew.some(({ key }) => key === member.key));
            const before = cast.crews.slice(0, mine).some((crew) => crew.some(({ role }) => role === 'coder'));
            const shared = cast.crews.flat().filter(({ role }) => role === 'coder').length > 1;
            const knows = lists.filter((list) => list.told).map((list) => list.name.toLowerCase());
            return [
                shared ? 'The whole task, and its own part of it.' : 'The task.',
                earlier,
                again && !!run.failed_checks && 'What the failed checks printed.',
                before
                    ? 'A sealed copy with what the agents before it made.'
                    : run.carries_on
                      ? 'A sealed copy with the change so far.'
                      : 'A sealed copy of the code.',
                !!testWriter(cast) && 'The tests, locked.',
                !member.part && knows.length > 0 && `Your security lists for ${listed(knows)}.`,
                !member.part && !!lessons?.told.length && `${count(lessons.told.length, 'lesson')} from earlier runs.`,
            ];
        }
        case 'reviewer':
            return ['The task.', 'The change, in a fresh copy.'];
        case 'security':
            return [
                'The task.',
                'The change, in a fresh copy.',
                lists.length > 0 && `Your lists for ${listed(lists.map((list) => list.name.toLowerCase()))}.`,
            ];
        case 'guide':
            return [
                'The task.',
                'The change, in a fresh copy.',
                usedBy.length > 0 && `The names of ${count(usedBy.length, 'project')} that may need the change.`,
            ];
        case 'proof':
            return ['What the task says of the bug.', 'The old code.'];
    }
}

function handedOver({ role, state, part, found }: Member, { run, team, security, proof }: Told, cast: Cast) {
    if (state === 'kept') return 'The tests of the attempt before. They still hold.';
    if (state !== 'done') return null;
    switch (role) {
        case 'lead': {
            const [parts, steps] = [cast.crews.flat().length, cast.crews.length];
            const plan = `A plan for ${count(parts, 'agent')}${steps > 1 ? `, one step after the other` : ''}.`;
            return team?.changed ? `${plan} A person changed it before the start.` : plan;
        }
        case 'tests':
            return part?.files === 0 ? 'No tests.' : `${count(part?.files ?? 1, 'file')} of tests, now locked.`;
        case 'coder': {
            if (run.mode === 'analyze') return 'What it found.';
            const files = part ? part.files : (run.changes?.length ?? null);
            if (files === null) return 'Its files. Tollgate looked at them itself.';
            return files === 0
                ? 'Nothing changed.'
                : `${count(files, 'file')}. Tollgate looked at ${files === 1 ? 'it' : 'them'} itself.`;
        }
        case 'reviewer':
            return found === 0 ? 'It found nothing.' : found === null ? 'Its answer.' : `${count(found, 'finding')}.`;
        case 'security':
            return standing((security?.topics ?? []).flatMap((list) => list.points)) || 'Its answer to every point.';
        case 'guide':
            return 'A guide to the change. It counts for nothing in the approval.';
        case 'proof':
            return proof?.stands ? `${verdict(proof.stands).title}.` : null;
    }
}

function neverSees({ key, role }: Member, { part: own }: Told, cast: Cast): string | null {
    const { crews } = cast;
    switch (role) {
        case 'tests':
            return 'The code the others write.';
        case 'coder': {
            if (own?.tests) return 'The code the others write.';
            const beside = crews.find((crew) => crew.some((one) => one.key === key))?.filter((one) => one.key !== key);
            return beside?.length ? `What is made beside it: ${listed(beside.map((one) => one.name))}.` : null;
        }
        case 'proof':
            return 'The change.';
        case 'reviewer':
        case 'security':
        case 'guide':
            return reading(cast).length > 1 ? 'What the others say of the change.' : null;
        default:
            return null;
    }
}

/** Where what it made can be read, if this page or another one has a place for it. */
function linkOf({ role, state, part }: Member, { run }: Told): Card['link'] {
    if (part?.run) return { href: `/runs/${part.run}`, says: 'Everything this agent did' };
    if (state !== 'done') return null;
    switch (role) {
        case 'lead':
            return { href: '#team', says: 'Read its plan' };
        case 'coder':
            return run.patch_hash ? { href: '#changes', says: 'Read its change' } : null;
        case 'reviewer':
            return run.review?.risk ? { href: '#risk', says: 'What the reviewers found' } : null;
        case 'security':
            return { href: '#security', says: 'See every point' };
        case 'guide':
            return run.patch_hash ? { href: '#changes', says: 'Read the guide' } : null;
        case 'proof':
            return { href: '#proof', says: 'See what it tried' };
        default:
            return null;
    }
}
