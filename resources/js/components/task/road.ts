import type { IconName } from '../icons';
import type { Told } from '../map/story';
import type { Cast, Member, State } from './cast';
import type { Load, Moment } from './moments';

/*
 * The road of one task, drawn flat: everyone who works on it in a row, in the order they get it,
 * and one truck that carries the work from each to the next.
 */

export type FigureKey = 'lead' | 'tests' | 'coder' | 'tollgate' | 'checker' | 'person';

/** Somebody at the road: an agent or several that do the same, Tollgate, or whoever it ends with. */
export interface Figure {
    key: FigureKey;
    icon: IconName;
    name: string;
    does: string;
    /** The agents it stands for. Tollgate and a person have none. */
    members: Member[];
}

/** Where the truck stands, and what is written on it. */
export interface Stand {
    /** How far along the road, from 0 to 1. */
    x: number;
    /** Who it stands at, unless it is between two of them. */
    at: FigureKey | null;
    tag: string;
    tone?: Load['tone'];
}

/** How somebody at the road stands. */
export type Look = 'ahead' | 'on' | 'you' | 'ok' | 'bad' | 'off';

const signs: Record<Member['role'], IconName> = {
    lead: 'structure',
    tests: 'lock',
    coder: 'edit',
    reviewer: 'analyze',
    security: 'guard',
    guide: 'rules',
    proof: 'retry',
};

/** Everyone at the road of a task, in the order they get it. */
export function figuresOf(told: Told, cast: Cast): Figure[] {
    const { run, loopRules } = told;
    const checked = run.mode !== 'analyze' && run.team_run_id === null && loopRules?.checks.length !== 0;
    const writers = cast.crews.flat();
    const tests = writers.filter(({ role }) => role === 'tests');
    const coders = writers.filter(({ role }) => role === 'coder');
    return [
        cast.lead && {
            key: 'lead' as const,
            icon: signs.lead,
            name: 'Planner',
            does: 'Plans the work',
            members: [cast.lead],
        },
        tests.length > 0 && tester(tests),
        coder(told, coders),
        {
            key: 'tollgate' as const,
            icon: 'check' as const,
            name: 'Tollgate',
            does: checked ? 'Runs your checks' : 'Holds your rules',
            members: [],
        },
        cast.readers.length > 0 && checker(cast.readers),
        person(told),
    ].filter((one) => one !== false && one !== null);
}

const tester = (members: Member[]): Figure => ({
    key: 'tests',
    icon: signs.tests,
    name: 'Tester',
    does: 'Writes the tests',
    members,
});

function coder({ run, part }: Told, members: Member[]): Figure {
    if (part?.tests) return { ...tester(members), key: 'coder' };
    const figure = { key: 'coder' as const, icon: signs.coder, name: 'Coder', does: 'Writes the code', members };
    if (run.mode === 'analyze') return { ...figure, icon: 'analyze', name: 'Reader', does: 'Reads the code' };
    if (run.shortens) return { ...figure, name: 'Writer', does: 'Writes the short file' };
    // A plan says how many there are, so until there is one nobody knows.
    return members.length === 1 ? figure : { ...figure, name: many(members, 'coder'), does: 'Write the code' };
}

function checker(members: Member[]): Figure {
    const [{ role }] = members;
    const alone: Record<string, [string, string]> = {
        security: ['Checker', 'Goes through your security lists'],
        guide: ['Explainer', 'Explains the change'],
        proof: ['Prover', 'Shows the bug, before and after'],
    };
    const [name, does] =
        members.length > 1
            ? [many(members, 'checker'), 'Look for mistakes']
            : (alone[role] ?? ['Checker', 'Looks for mistakes']);
    return { key: 'checker', icon: members.length > 1 ? 'analyze' : signs[role], name, does, members };
}

const many = (members: Member[], one: string) =>
    members.length === 0 ? `${one[0].toUpperCase()}${one.slice(1)}s` : `${members.length} ${one}s`;

function person({ run, requester, mayDecide }: Told): Figure {
    const figure = { key: 'person' as const, icon: 'person' as const, members: [] };
    if (run.team_run_id !== null) {
        return { ...figure, icon: 'team', name: 'The team', does: 'Goes on from it' };
    }
    if (run.mode === 'build') {
        return mayDecide
            ? { ...figure, name: 'You', does: 'Say yes or no' }
            : { ...figure, name: 'A person', does: 'Says yes or no' };
    }
    return requester.you
        ? { ...figure, name: 'You', does: 'Read the result' }
        : { ...figure, name: requester.name.split(' ')[0], does: 'Reads the result' };
}

/** Where the truck stands in each of a task's moments, one place after the other. */
export function standsOf(figures: Figure[], cast: Cast, moments: Moment[], first: Load[] = []): Stand[][] {
    const index = (key: FigureKey) => figures.findIndex((figure) => figure.key === key);
    const beside = (key: FigureKey) => ({ x: (index(key) + 0.5) / figures.length, at: key });
    const past = (key: FigureKey) => ({ x: (index(key) + 1) / figures.length, at: null });
    const place = (at: string): Pick<Stand, 'x' | 'at'> => {
        const [kind, which] = [at.split(':')[0], at.slice(at.indexOf(':') + 1)];
        switch (kind) {
            case 'inside':
            case 'garage':
                return { x: 0.5 / figures.length, at: null };
            case 'yard':
                return beside(figures.find(({ members }) => members.some(({ key }) => key === which))?.key ?? 'coder');
            case 'plan':
                return past('lead');
            case 'lock':
                return past('tests');
            case 'join':
                return Number(which) === cast.crews.length - 1 ? past('coder') : beside('coder');
            case 'desks':
                return beside(index('checker') === -1 ? 'person' : 'checker');
            case 'gate':
            case 'whole':
                return beside('person');
            case 'bridge':
            case 'host':
                return { x: 1, at: null };
            default:
                return beside('tollgate');
        }
    };
    let before = first;
    /** Where it was last. What is turned back stays with whoever turned it back. */
    let was = place(first.find(({ at }) => at !== 'back')?.at ?? 'arch');
    return moments.map(({ frames }) =>
        frames.map((loads) => {
            const moved = loads.filter((load) => !before.some(({ id, at }) => id === load.id && at === load.at));
            const [load, ...more] = moved.length > 0 ? moved : loads;
            before = loads;
            if (load.at !== 'back') was = place(load.at);
            return {
                ...was,
                tag: more.length > 0 ? `${more.length + 1} parts` : load.carries,
                ...(load.tone ? { tone: load.tone } : {}),
            };
        }),
    );
}

/** How everybody at the road stands at a moment, with the agents as `states` has them. */
export function looksOf(
    figures: Figure[],
    stands: Stand[][],
    index: number,
    states: Record<string, State>,
    /** What a person is waited for, if anything. */
    waits: 'plan' | 'gate' | null,
): Record<string, Look> {
    const here = stands[index][stands[index].length - 1];
    const seen = stands.slice(0, index + 1).flatMap((way) => way.map(({ at }) => at));
    const look = ({ key, members }: Figure, place: number): Look => {
        if (members.length > 0) return ofAll(members.map((member) => states[member.key] ?? member.state));
        if (key === 'person' && waits) return 'you';
        if (here.at === key) return here.tone === 'bad' ? 'bad' : here.tone === 'you' ? 'you' : 'on';
        const passed = key === 'person' ? here.x === 1 : seen.includes(key);
        return passed && here.x > (place + 0.5) / figures.length ? 'ok' : 'ahead';
    };
    return Object.fromEntries(figures.map((figure, place) => [figure.key, look(figure, place)]));
}

/** The same while the truck is still under way at `stand`: nobody further on has done anything yet. */
export function underWay(looks: Record<string, Look>, figures: Figure[], stand: Stand): Record<string, Look> {
    const look = ({ key }: Figure, place: number): Look => {
        if (stand.at === key) return stand.tone === 'bad' ? 'bad' : stand.tone === 'you' ? 'you' : 'on';
        if (looks[key] === 'off') return 'off';
        return looks[key] === 'ok' && (place + 0.5) / figures.length < stand.x ? 'ok' : 'ahead';
    };
    return Object.fromEntries(figures.map((figure, place) => [figure.key, look(figure, place)]));
}

/** How several who do the same stand together. */
function ofAll(states: State[]): Look {
    const is = (...these: State[]) => states.some((state) => these.includes(state));
    if (is('failed')) return 'bad';
    if (is('working')) return 'on';
    if (is('ahead', 'waiting')) return 'ahead';
    return is('done', 'kept') ? 'ok' : 'off';
}

/** How one agent stands, as the road shows it. */
export const lookOf = (state: State): Look => ofAll([state]);
