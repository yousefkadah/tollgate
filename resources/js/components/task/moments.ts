import type { RunStep } from '../../types';
import type { Told } from '../map/story';
import { type Cast, type Member, type State, everyone, firstCoder, reading, testWriter } from './cast';
import { type At, type Ends, type PlaceKey, type Track, trackOf } from './track';

/** What one truck carries, and where to. */
export interface Load {
    id: number;
    at: At;
    /** Where one that is new sets off. */
    from?: At;
    carries: string;
    /** Whether it was turned back, or waits for a person. */
    tone?: 'bad' | 'you';
}

/** A moment of a task: who works, and where its trucks are. */
export interface Moment {
    key: string;
    /** The step of the run it belongs to, by its place. */
    step: number;
    /** The place or the agent it is about. */
    about: PlaceKey | `yard:${string}` | 'desks';
    /** Where the trucks go, one picture after the other. The last is how it stays. */
    frames: Load[][];
    /** The agents that are at work. */
    busy: string[];
    /** What happens, where the run's own step doesn't say it. */
    words: { title: string; text: string } | null;
    /** How everyone stands, where the cast doesn't say it. */
    states?: Record<string, State>;
}

/** What happened to a task so far, and what comes after that. */
export interface Tale {
    moments: Moment[];
    /** The moment the run is at. */
    here: number;
}

/** The truck with the whole change. Those with one part each have the numbers after it. */
const WHOLE = 0;

const plural = (count: number, one: string) => `${count} ${count === 1 ? one : `${one}s`}`;

/** What an agent sends on: its files, or its part of the plan while nobody knows how many they are. */
const made = ({ name, part }: Member) =>
    part?.files ? plural(part.files, 'file') : part?.files === 0 ? 'No change' : name;

/** Where a run's road ends, and what is on it. */
export function trackFor({ run }: Told, cast: Cast): Track {
    const part = run.team_run_id !== null;
    const ends: Ends = part ? 'join' : run.mode === 'build' ? 'host' : 'gate';
    return trackOf(cast, { checked: run.mode !== 'analyze' && !part, ends });
}

/** Every moment of a task that goes well, for the steps in `keys`. */
export function wayOf(cast: Cast, keys: string[], carries: { task: string; change: string; out: string }): Moment[] {
    const moments: Moment[] = [];
    /** Where the change is, for the trucks that set off next. */
    let from: At = 'inside';
    let whole = true;
    const on = (key: string): Load[][] => {
        switch (key) {
            case 'sealed':
                return [[one('garage', carries.task)]];
            case 'scope':
                return [[one('arch', carries.change)]];
            case 'verified':
                return [[one('hall', carries.change)]];
            case 'delivered':
                return [[one('bridge', carries.change)], [one('host', carries.out)]];
            default:
                return [[one('host', carries.out)]];
        }
    };
    const one = (at: At, what: string): Load => {
        const load: Load = { id: WHOLE, at, carries: what, ...(whole ? {} : { from }) };
        whole = true;
        from = at;
        return load;
    };
    const add = (key: string, step: number, moment: Partial<Moment> & Pick<Moment, 'about' | 'frames'>) =>
        moments.push({ key, step, busy: [], words: null, ...moment });

    const crew = (index: number, step: number) => {
        const members = cast.crews[index];
        const about = `yard:${members[0].key}` as const;
        const busy = members.map((member) => member.key);
        const tests = members[0].role === 'tests';
        const alone = cast.crews.flat().length === 1;
        if (members[0].state === 'kept') {
            // An earlier attempt’s tests stay where they are locked, and nobody writes them again.
            return add(`crew:${index}`, step, { about: 'lock', busy, frames: [[one('lock', 'The tests')]] });
        }
        if (members.length === 1) {
            const [member] = members;
            const what = tests || !member.part ? carries.task : member.name;
            const words = alone ? null : crewSays(cast, index);
            add(`crew:${index}`, step, { about, busy, frames: [[one(`yard:${member.key}`, what)]], words });
        } else {
            const start = from;
            whole = false;
            add(`crew:${index}`, step, {
                about,
                busy,
                frames: [members.map(({ key, name }, place) => part(place, `yard:${key}`, name, start))],
                words: crewSays(cast, index),
            });
        }
        if (tests) return add('lock', step, { about: 'lock', frames: [[one('lock', 'The tests')]] });
        // One agent's change needs no putting together.
        if (alone) return;
        const at = `join:${index}` as const;
        const last = index === cast.crews.length - 1;
        const driven = whole ? [one(at, made(members[0]))] : members.map((one, place) => part(place, at, made(one)));
        from = at;
        add(`join:${index}`, step, {
            about: at,
            frames: [driven, [one(at, last ? 'One change' : 'The change so far')]],
            words: last
                ? null
                : {
                      title: 'Tollgate puts together what they made',
                      text: 'It compares every file with the sealed copy itself. The next agents start from the result.',
                  },
        });
    };

    keys.forEach((key, step) => {
        if (key === 'plan') {
            add('lead', step, {
                about: 'yard:lead',
                busy: ['lead'],
                frames: [[one('yard:lead', carries.task)]],
                words: {
                    title: 'The lead reads the code and plans',
                    text: 'It says which agent does what, and which files each may change. It changes nothing itself.',
                },
            });
            add('plan', step, { about: 'plan', frames: [[one('plan', 'The plan')]] });
        } else if (key === 'tests' || key === 'agent') {
            const before = moments.length;
            cast.crews.forEach((members, index) => {
                if ((key === 'tests') === (members[0].role === 'tests')) crew(index, step);
            });
            // Before there is a plan, nobody is known who could work.
            if (moments.length === before) {
                const at = cast.lead ? 'plan' : 'garage';
                add(key, step, { about: at, frames: [[one(at, carries.task)]] });
            }
        } else if (key === 'approved') {
            const readers = reading(cast);
            if (readers.length > 0) {
                add('read', step, {
                    about: 'desks',
                    busy: readers.map((member) => member.key),
                    frames: [[one('desks', carries.change)]],
                    words: readersSay(readers),
                });
            }
            add('gate', step, { about: 'gate', frames: [[one('gate', carries.change)]] });
        } else if (key === 'finished') {
            const at = keys.includes('approved') ? 'host' : 'gate';
            add('finished', step, { about: at, frames: [[one(at, carries.out)]] });
        } else {
            const about = ({ sealed: 'garage', scope: 'rules', verified: 'checks' } as const)[key] ?? 'host';
            add(key, step, { about, frames: on(key) });
        }
    });
    return moments;
}

const part = (place: number, at: At, carries: string, from?: At): Load => ({
    id: place + 1,
    at,
    carries,
    ...(from ? { from } : {}),
});

/** What is said while the change is read, before a person is asked. */
function readersSay(readers: Member[]): Moment['words'] {
    if (readers.every(({ role }) => role === 'guide')) {
        return {
            title: 'Another agent explains it',
            text: 'It writes a guide to the change for whoever reads it. That counts for nothing in the approval.',
        };
    }
    return {
        title: readers.length === 1 ? 'Another agent reads it' : 'Other agents read it',
        text: 'The checks passed. What they find can ask for more care from whoever approves, never for less.',
    };
}

function crewSays({ crews }: Cast, index: number): Moment['words'] {
    const members = crews[index];
    if (members[0].role === 'tests') {
        return {
            title: 'One agent writes the tests',
            text: 'It can write nothing but tests, and there is no code for them yet.',
        };
    }
    const tested = crews.some((crew) => crew[0].role === 'tests');
    const later = crews.slice(0, index).some((crew) => crew[0].role === 'coder');
    const title =
        members.length > 1
            ? `${members.length} agents work at the same time`
            : later
              ? 'The next agent goes on'
              : tested
                ? 'Another agent writes the code'
                : 'One agent works';
    const own = `${members.length > 1 ? 'Each has' : 'It has'} a sealed copy of its own${later ? ', with what the agents before made' : ''}.`;
    const locked = tested ? 'The tests in it are locked, and so is every file' : 'Every file';
    return { title, text: `${own} ${locked} outside its part${tested ? '' : ' is locked'}.` };
}

/** A run's story: the way its change takes, with where it really went and where it is now. */
export function taleOf(told: Told, cast: Cast): Tale {
    const { run, steps } = told;
    const files = run.changes?.length;
    const moments = wayOf(
        cast,
        steps.map((step) => step.key),
        {
            task: run.attempt > 1 ? 'The task, again' : 'The task',
            change: files ? plural(files, 'file') : 'The change',
            out: run.mode === 'analyze' ? 'What it found' : files ? plural(files, 'file') : 'The change',
        },
    );
    if (run.team_run_id !== null) {
        const last = moments[moments.length - 1];
        moments[moments.length - 1] = { ...last, about: 'whole', frames: [[{ ...last.frames[0][0], at: 'whole' }]] };
    }
    const here = hereIn(moments, told, cast);
    const step = steps[moments[here].step];
    if (step.state === 'failed') moments[here] = turnedBack(moments[here], told, cast);
    else if (step.key === 'delivered' && step.state === 'current') {
        moments[here] = { ...moments[here], frames: moments[here].frames.slice(0, 1) };
    }
    if (run.status === 'queued') {
        moments[here] = { ...moments[here], frames: [[{ ...moments[here].frames[0][0], at: 'inside' }]] };
    }
    if (waitsForPerson(told)) {
        const { frames } = moments[here];
        const found = cast.readers.reduce((sum, reader) => sum + (reader.found ?? 0), 0);
        const waits = frames[frames.length - 1].map((load): Load => ({
            ...load,
            tone: 'you',
            carries: load.at === 'gate' && found > 0 ? plural(found, 'finding') : load.carries,
        }));
        moments[here] = { ...moments[here], frames: [...frames.slice(0, -1), waits] };
    }
    return { moments, here };
}

const waitsForPerson = ({ run, ownComputer }: Told): boolean =>
    ['awaiting_plan', 'awaiting_approval'].includes(run.status) ||
    (run.status === 'running' && ownComputer !== null && !ownComputer.opened);

/** The moment a run is at, among those of the step it is on. */
function hereIn(moments: Moment[], { run, steps, team }: Told, cast: Cast): number {
    const stopped = steps.findIndex((step) => step.state === 'current' || step.state === 'failed');
    const at = stopped === -1 ? steps.length - 1 : stopped;
    const step: RunStep = steps[at];
    const last = moments.findLastIndex((moment) => moment.step === at);
    const find = (key: string) => {
        const found = moments.findIndex((moment) => moment.key === key);
        return found === -1 ? last : found;
    };
    if (step.state === 'done') return last;
    switch (step.key) {
        case 'plan':
            return team?.plan || team?.failure ? find('plan') : find('lead');
        case 'tests':
            return find('crew:0');
        case 'agent':
            return find(`crew:${Math.min(team?.joined_steps ?? 0, cast.crews.length - 1)}`);
        case 'approved': {
            const waits = run.status !== 'running' && !['failed', 'stopped'].includes(run.status);
            const unread = reading(cast).some(({ state }) => state === 'ahead' || state === 'working');
            return !waits && (run.status === 'running' || unread) ? find('read') : last;
        }
        default:
            return last;
    }
}

/** The moment to show for a step or a place that somebody picks: where the task is, if that is there. */
export function momentOf({ moments, here }: Tale, what: { step: number } | { about: string }): number | null {
    const is = (one: Moment) => ('step' in what ? one.step === what.step : one.about === what.about);
    if (is(moments[here])) return here;
    // A step is about how it ended, and a place about what happened there first.
    const found = 'step' in what ? moments.findLastIndex(is) : moments.findIndex(is);
    return found === -1 ? null : found;
}

/** A moment the change didn't get past: it goes to the lot, or back to whoever goes on with it. */
function turnedBack(moment: Moment, { run }: Told, cast: Cast): Moment {
    const [first] = moment.frames;
    const whole = first.find((load) => load.id === WHOLE);
    // What an agent couldn't finish stays with it.
    if (!whole || whole.at.startsWith('yard:') || ['garage', 'lock', 'plan'].includes(whole.at)) return moment;
    if (moment.about === 'host') return moment.key === 'merged' ? moment : back(moment, [], 'Not delivered');
    if (run.status === 'sent_back') {
        const next = testWriter(cast) ?? firstCoder(cast);
        if (!next) return moment;
        return { ...moment, frames: [first, [{ id: WHOLE, at: `yard:${next.key}`, carries: 'Notes', tone: 'you' }]] };
    }
    return back(moment, [first], turnedBackBy(moment, run));
}

/** What the truck of a change says that was turned back, if a rule, a check or a person did that. */
function turnedBackBy({ about }: Moment, { status, report }: Told['run']): string {
    if (status === 'rejected') return 'Refused';
    if (status === 'declined') return 'Declined';
    return about === 'checks' && status === 'failed' && report ? 'Checks failed' : 'Stopped';
}

const back = (moment: Moment, before: Load[][], carries: string): Moment => ({
    ...moment,
    about: 'back',
    frames: [...before, [{ id: WHOLE, at: 'back', carries, tone: 'bad' }]],
});

const over: State[] = ['done', 'kept', 'failed', 'stopped', 'nothing'];

/** How everyone stands at a moment: as the run says at the one it is at, and as it was before that. */
export function statesAt(cast: Cast, { moments, here }: Tale, index: number): Record<string, State> {
    const own = moments[index].states;
    if (own) return own;
    return Object.fromEntries(
        everyone(cast).map(({ key, role, state }): [string, State] => {
            if (index >= here) return [key, state];
            // A person asks for a proof once there is something to decide, and nothing waits for it.
            const proves = role === 'proof';
            const at = moments.findIndex((moment) => (proves ? moment.key === 'gate' : moment.busy.includes(key)));
            if (at === -1 || at > index) return [key, 'ahead'];
            if (at === index && !proves) return [key, state === 'kept' ? state : 'working'];
            return [key, over.includes(state) ? state : 'done'];
        }),
    );
}

export const endOf = ({ frames }: Moment): Load[] => frames[frames.length - 1];

/**
 * What the road shows on the way from the moment it shows now to another. A run that goes `on` is
 * shown all of its way. For a moment somebody picks, the trucks start where the one before ended,
 * or at `first`.
 */
export function played(
    moments: Moment[],
    from: number | null,
    to: number,
    on: boolean,
    first?: Load[],
): { start: Load[] | null; frames: Load[][] } {
    if (from === to) return { start: null, frames: [] };
    if (from === null && !first) return { start: endOf(moments[to]), frames: [] };
    if (from !== null && to > from && (on || to === from + 1)) {
        return { start: null, frames: moments.slice(from + 1, to + 1).flatMap((moment) => moment.frames) };
    }
    const garage = moments[0].frames[0].map((load): Load => ({ ...load, at: 'inside' }));
    return { start: to > 0 ? endOf(moments[to - 1]) : (first ?? garage), frames: moments[to].frames };
}
