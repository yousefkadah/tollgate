import type { TeamPart } from '../../types';
import type { Told } from '../map/story';
import { type Cast, type Member, type State, everyone, firstCoder, reading, testWriter } from './cast';
import { type Load, type Moment, endOf, statesAt, taleOf, trackFor, wayOf } from './moments';
import { type At, type Track, trackOf } from './track';

/** Something that could happen to a task, played by the rules its run has. None of it happened. */
export interface WhatIf {
    key: 'protected' | 'test' | 'beside' | 'wrong' | 'back' | 'late' | 'team' | 'well';
    /** What happens, in a few words. */
    ask: string;
    cast: Cast;
    /** Where the trucks are before it begins. */
    start: Load[];
    moments: Moment[];
}

const WHOLE = 0;
/** A truck of its own for the attempt that follows a failed one. */
const NEXT = 90;

/** The road a story is on: the run's own, unless it has other agents. */
export function trackIn(told: Told, { key, cast }: WhatIf): Track {
    return key === 'team' ? trackOf(cast, { checked: true, ends: 'host' }) : trackFor(told, cast);
}

type Say = [title: string, text: string];

/** What could happen to this task that its own rules have an answer for. */
export function whatIfs(told: Told, cast: Cast): WhatIf[] {
    const { run, loopRules } = told;
    if (!loopRules) return [];
    const part = run.team_run_id !== null;
    const builds = run.mode === 'build' && !part;
    const again = run.attempt < loopRules.attempts;
    const coder = firstCoder(cast);
    if (!coder) return [];
    const beside = cast.crews.flat().filter((member) => member.role === 'coder' && member.key !== coder.key);
    const story = (key: WhatIf['key'], ask: string, from: At, ...moments: Moment[]): WhatIf => ({
        key,
        ask,
        cast,
        start: [load(from, 'The change')],
        moments,
    });
    const stories: (WhatIf | false)[] = [
        !part && beside.length === 0 && !testWriter(cast) && touches(told, cast, coder, story),
        !!testWriter(cast) && editsTest(cast, coder, story),
        (part || beside.length > 0) && leavesPart(cast, coder, beside, part, story),
        run.mode !== 'analyze' && !part && loopRules.checks.length > 0 && fails(told, cast, coder, story),
        builds && again && sentBack(told, cast, coder, story),
        builds && changedLate(told, cast, story),
        builds && !run.shortens && told.team === null && loopRules.team_size > 1 && asTeam(told, cast),
    ];
    const happened = own(told);
    return stories.filter((one): one is WhatIf => one !== false && !happened.includes(one.key));
}

/** What did happen to a run. The run shows that itself. */
function own({ run, steps, team }: Told): WhatIf['key'][] {
    const refused: WhatIf['key'][] = ['protected', 'test', 'beside'];
    switch (steps.find((step) => step.state === 'failed')?.key) {
        case 'tests':
        case 'agent':
            // The rules may have refused that part. Its own page says why it didn’t work out.
            return team?.plan?.parts.some((part) => part.state === 'failed') ? refused : [];
        case 'scope':
            return refused;
        case 'verified':
            return ['wrong'];
        case 'approved':
            return run.status === 'sent_back' ? ['back'] : [];
        case 'delivered':
            return run.status === 'blocked' ? ['late'] : [];
        default:
            return [];
    }
}

type Tell = (key: WhatIf['key'], ask: string, from: At, ...moments: Moment[]) => WhatIf;

const load = (at: At, carries: string, tone?: Load['tone'], from?: At): Load => ({
    id: WHOLE,
    at,
    carries,
    ...(tone ? { tone } : {}),
    ...(from ? { from } : {}),
});

const moment = (
    key: string,
    about: Moment['about'],
    frames: Load[][],
    [title, text]: Say,
    states: Record<string, State>,
): Moment => ({ key, step: 0, about, frames, busy: [], words: { title, text }, states });

/** Everyone as they are when the ones in `now` are at it: those before them done, the others not yet. */
function standing(cast: Cast, now: string[], as: State = 'working', more: Record<string, State> = {}) {
    const all = everyone(cast).map(({ key }) => key);
    const first = now.length > 0 ? Math.min(...now.map((key) => all.indexOf(key))) : all.length;
    return Object.fromEntries(
        all.map((key, index): [string, State] => [
            key,
            more[key] ?? (now.includes(key) ? as : index < first ? 'done' : 'ahead'),
        ]),
    );
}

/** Everyone who writes is done, and nobody has read it yet. */
const written = (cast: Cast) =>
    standing(
        cast,
        cast.readers.map(({ key }) => key),
        'ahead',
    );

/** The pattern that says most: one of the person's own rules, if there is one. */
const telling = (patterns: string[]) =>
    patterns.find((pattern) => !['.git/**', '.tollgate/**'].includes(pattern)) ?? patterns[0] ?? '.git/**';

function touches({ run, loopRules }: Told, cast: Cast, coder: Member, story: Tell): WhatIf {
    const pattern = telling(loopRules!.protected);
    const reads = run.mode === 'analyze';
    return story(
        'protected',
        reads ? 'It changes a file anyway' : 'It changes a protected file',
        'garage',
        moment(
            'strays',
            `yard:${coder.key}`,
            [[load(`yard:${coder.key}`, 'The task')]],
            reads
                ? ['The agent was only asked to read', 'Say it changes a file all the same.']
                : [
                      'The agent also changes a protected file',
                      `Your rules protect ${pattern}. Say it changes one of those files all the same.`,
                  ],
            standing(cast, [coder.key]),
        ),
        moment(
            'refused',
            'back',
            [[load('arch', 'The change')], [load('back', 'Refused', 'bad')]],
            [
                'Your rules refuse the whole change',
                reads
                    ? 'A run like this changes nothing. Tollgate compares every file with the sealed copy itself, so it shows.'
                    : 'Tollgate compares every file with the sealed copy itself, so it shows. Nobody has to read the change, and nothing reached your code.',
            ],
            written(cast),
        ),
    );
}

function editsTest(cast: Cast, coder: Member, story: Tell): WhatIf {
    const others = cast.crews.flat().filter((one) => one.role === 'coder' && one.key !== coder.key);
    return stray('test', 'The coder changes a test', cast, coder, others, story, [
        [
            `${coder.name} wants its work to pass`,
            'So it changes one of the tests. But the tests are locked: only the test writer may change them.',
        ],
        [
            'Your rules refuse it',
            'Tollgate compares every file with the sealed copy itself, so it shows. The run stops, and you see which file it was.',
        ],
    ]);
}

function leavesPart(cast: Cast, coder: Member, beside: Member[], alone: boolean, story: Tell): WhatIf {
    const other = beside[0]?.name;
    return stray(
        'beside',
        other ? 'It changes another agent’s file' : 'It leaves its part',
        cast,
        coder,
        beside,
        story,
        [
            other
                ? [`${coder.name} changes a file of ${other}`, 'It may change only the files of its own part.']
                : ['The agent changes a file outside its part', 'It may change only the files of its own part.'],
            [
                alone ? 'Its whole part is refused' : 'Its whole part is refused, and the team stops',
                'Tollgate looks at the files itself, not at what the agent says. Nothing reached your code.',
            ],
        ],
    );
}

/** One agent of several changes what isn't its own. Its part is refused, and everyone with it. */
function stray(
    key: WhatIf['key'],
    ask: string,
    cast: Cast,
    coder: Member,
    others: Member[],
    story: Tell,
    [strays, refused]: [Say, Say],
): WhatIf {
    const crew = cast.crews.find((members) => members.some((one) => one.key === coder.key))!;
    const start: At = testWriter(cast) ? 'lock' : cast.lead ? 'plan' : 'garage';
    const many = crew.length > 1;
    // Each of several has a truck of its own.
    const truck = (member: Member, at: At, carries: string, tone?: Load['tone']): Load =>
        many ? { ...load(at, carries, tone, start), id: 1 + crew.indexOf(member) } : load(at, carries, tone);
    const rest = crew.filter((one) => one.key !== coder.key).map((one) => truck(one, `yard:${one.key}`, one.name));
    const stopped = Object.fromEntries(others.map((one): [string, State] => [one.key, 'stopped']));
    return story(
        key,
        ask,
        start,
        moment(
            'strays',
            `yard:${coder.key}`,
            [crew.map((one) => truck(one, `yard:${one.key}`, one.name))],
            strays,
            standing(
                cast,
                crew.map((one) => one.key),
            ),
        ),
        moment(
            'refused',
            'back',
            [
                [...rest, truck(coder, 'arch', coder.name)],
                [...rest, truck(coder, 'back', 'Refused', 'bad')],
            ],
            refused,
            standing(
                cast,
                crew.map((one) => one.key),
                'stopped',
                { ...stopped, [coder.key]: 'failed' },
            ),
        ),
    );
}

/** What the next attempt after failed checks begins with. */
function goesOnFrom({ run, team }: Told, cast: Cast): string {
    if (testWriter(cast)) return 'The tests stay as they are. An agent works on the code again.';
    if (team) return 'One agent goes on from what the team made.';
    return run.carries_on ? 'It goes on from the change so far.' : 'It starts from the same sealed code.';
}

function fails(told: Told, cast: Cast, coder: Member, story: Tell): WhatIf {
    const { run, loopRules, requester } = told;
    const { checks, retries_checks: retries, attempts } = loopRules!;
    const again = retries && run.attempt < attempts;
    const lot = load('back', 'Checks failed', 'bad');
    const next: Moment = again
        ? moment(
              'again',
              `yard:${coder.key}`,
              [[lot, { ...load(`yard:${coder.key}`, 'What failed', undefined, 'inside'), id: NEXT }]],
              [
                  'Tollgate tries again by itself',
                  `Attempt ${run.attempt + 1} of ${attempts} is told what failed. ${goesOnFrom(told, cast)}`,
              ],
              standing(cast, [coder.key]),
          )
        : moment(
              'ends',
              'back',
              [[lot]],
              requester.you
                  ? [
                        'The run ends, and you hear why',
                        'Nobody is asked to read it. You see what the check printed, and can try the task again with that in front of you.',
                    ]
                  : [
                        `The run ends, and ${requester.name} hears why`,
                        'Nobody is asked to read it. This page shows what the check printed, for whoever tries the task again.',
                    ],
              written(cast),
          );
    return story(
        'wrong',
        'The code is wrong',
        'arch',
        moment(
            'fails',
            'checks',
            [[load('hall', 'The change')], [lot]],
            [
                `The check “${checks[0]}” fails`,
                'Your checks run on the exact change, in a fresh sandbox no agent touched. An agent’s word that all is well counts for nothing.',
            ],
            written(cast),
        ),
        next,
    );
}

function sentBack({ run, loopRules, mayDecide: yours }: Told, cast: Cast, coder: Member, story: Tell): WhatIf {
    const writer = testWriter(cast);
    const first = writer ?? coder;
    const says = yours ? 'You say what is missing' : 'They say what is missing';
    const notes = yours ? 'Your notes' : 'The notes';
    const team = cast.crews.flat().length > 1;
    const attempt = `${run.attempt + 1} of ${loopRules!.attempts}`;
    const goesOn = moment(
        'goes-on',
        `yard:${coder.key}`,
        [...(writer ? [[load('lock', 'The tests')]] : []), [load(`yard:${coder.key}`, 'Notes and change')]],
        [
            'Then one agent goes on with the code',
            `It starts from the change so far, and has ${yours ? 'your' : 'their'} notes.`,
        ],
        standing(cast, [coder.key]),
    );
    return story(
        'back',
        yours ? 'You send it back' : 'Someone sends it back',
        'gate',
        moment(
            'notes',
            `yard:${first.key}`,
            [[load('gate', notes, 'you')], [load(`yard:${first.key}`, notes, 'you')]],
            [
                writer ? `${says}, and the test writer reads it first` : says,
                writer
                    ? 'It adds a test for it, if that can be tested. Nothing has reached your code.'
                    : `The agent gets ${yours ? 'your' : 'their'} notes and works on it again. Nothing has reached your code.`,
            ],
            standing(cast, [first.key]),
        ),
        ...(team ? [goesOn] : []),
        moment(
            'returns',
            'gate',
            [[load('arch', 'The change')], [load('hall', 'The change')], [load('gate', 'The change', 'you')]],
            [
                `Attempt ${attempt} ${yours ? 'comes to you' : 'waits for a person'}`,
                'Your rules and your checks looked at all of it again, from the start.',
            ],
            standing(cast, []),
        ),
    );
}

const changedLate = ({ mayDecide: yours }: Told, cast: Cast, story: Tell): WhatIf =>
    story(
        'late',
        yours ? 'A line changes after your yes' : 'A line changes after the yes',
        reading(cast).length > 0 ? 'desks' : 'hall',
        moment(
            'yes',
            'gate',
            [[load('gate', 'The change', 'you')]],
            [
                yours ? 'You approve one exact change' : 'Someone approves one exact change',
                `${yours ? 'Your' : 'Their'} yes holds for its hash: a short number worked out from every byte of it.`,
            ],
            standing(cast, []),
        ),
        moment(
            'refused',
            'back',
            [[load('back', yours ? 'Not what you read' : 'Not what they read', 'bad')]],
            [
                'Then one line changes, and nothing ships',
                `Before anything goes out, Tollgate works out the hash once more. It isn’t the one ${yours ? 'you' : 'they'} approved.`,
            ],
            standing(cast, []),
        ),
    );

const example = (title: string, step: number, tests = false): TeamPart => ({
    title,
    task: 'Its own part of the task.',
    paths: [tests ? 'tests/**' : `${title.toLowerCase().replace(' ', '-')}/**`],
    step,
    tests,
    state: 'later',
    run: null,
    since: null,
    until: null,
    files: null,
    said: null,
    failure: null,
    spent_cents: null,
});

/** The same task with a lead, two agents for the code and a test writer, where the rules leave room for one. */
function asTeam(told: Told, cast: Cast): WhatIf {
    const tested = told.loopRules!.test_writer;
    const parts = [...(tested ? [example('The tests', 1, true)] : []), example('Part one', 2), example('Part two', 2)];
    const member = (part: TeamPart, place: number): Member => ({
        ...cast.crews[0][0],
        key: `part:${place}`,
        role: part.tests ? 'tests' : 'coder',
        name: part.tests ? 'Test writer' : part.title,
        state: 'ahead',
        took: null,
        why: null,
        part,
    });
    const members = parts.map(member);
    const team: Cast = {
        lead: { ...cast.crews[0][0], key: 'lead', role: 'lead', name: 'Lead', state: 'ahead', took: null, why: null },
        crews: [...(tested ? [members.slice(0, 1)] : []), members.slice(-2)],
        readers: reading(cast).map((reader) => ({ ...reader, state: 'ahead' })),
    };
    const keys = ['sealed', 'plan', ...(tested ? ['tests'] : []), 'agent', 'scope', 'verified', 'approved'];
    const way = wayOf(team, keys, { task: 'The task', change: 'One change', out: '' });
    return {
        key: 'team',
        ask: told.run.attempt > 1 ? 'A team had shared it' : 'A team shares it',
        cast: team,
        start: way[0].frames[0],
        moments: allWell(told, team, way).slice(1),
    };
}

/** How a task will go from where it is, if nothing goes wrong, up to the person who decides on it. */
export function goesWell(told: Told, cast: Cast): WhatIf | null {
    const { run, steps, loopRules, ownComputer } = told;
    const left = steps.some((step) => step.state === 'current') && !steps.some((step) => step.state === 'failed');
    if (!loopRules || !left || !firstCoder(cast)) return null;
    const { moments, here } = taleOf(told, cast);
    const gate = moments.findIndex((moment) => moment.key === 'gate');
    // Nobody is at work yet where a person still has to open the agent.
    const first = run.status === 'running' && ownComputer?.opened === false ? here : here + 1;
    const end = (gate === -1 ? moments.length : gate + 1) - first;
    if (end < 2) return null;
    return {
        key: 'well',
        ask: 'See how it will go',
        cast,
        start: endOf(moments[Math.max(first - 1, 0)]).map(calm),
        moments: allWell(told, cast, moments).slice(first, first + end),
    };
}

/** Without what a person has to do about it. */
const calm = ({ tone: _tone, ...load }: Load): Load => load;

/** The moments of a task on which everything goes well, with who is at work at each and what is said of it. */
function allWell(told: Told, cast: Cast, moments: Moment[]): Moment[] {
    const says = goingWell(told, cast);
    return moments.map((one, index) => {
        const [title, text] = says[one.key] ?? [];
        const frames = one.frames.map((loads) => loads.map(calm));
        return {
            ...one,
            words: title ? { title, text } : one.words,
            frames: one.key === 'gate' ? [[{ ...frames[0][0], tone: 'you' as const }]] : frames,
            states: statesAt(cast, { moments, here: moments.length }, index),
        };
    });
}

/** Who starts a plan, or that nobody has to. */
function planStarts({ team, requester }: Told): Say {
    if (team?.see_first === false) {
        return ['The plan starts by itself', 'Nobody asked to read it first. It allows no more than your rules do.'];
    }
    return requester.you
        ? ['You read the plan and start it', 'You can change it first. Starting it approves no code.']
        : [`${requester.name} reads the plan and starts it`, 'It can be changed first. Starting it approves no code.'];
}

/** The change before whoever decides about it. */
function atTheGate(several: boolean, yours: boolean): Say {
    if (yours) {
        return several
            ? ['You approve once', 'One change, however many agents worked on it.']
            : ['It comes to you', 'You read it and approve this exact change, send it back or decline it.'];
    }
    return [
        several ? 'One change waits for a person' : 'It waits for a person',
        'They read it and approve this exact change, send it back or decline it.',
    ];
}

/** What is said of the moments the road itself has no words for. */
function goingWell(told: Told, { crews }: Cast): Record<string, Say> {
    const { run, loopRules, requester, mayDecide } = told;
    const several = crews.flat().length > 1;
    return {
        sealed: ['Your code is sealed', 'The agents work on a copy of it, never on your real code.'],
        plan: planStarts(told),
        ...(several
            ? {}
            : {
                  'crew:0': ['The agent works', 'It has the task and a sealed copy of the code, never your real code.'],
              }),
        ...(crews[0]?.[0].state === 'kept'
            ? {
                  'crew:0': [
                      'The tests stay as they were',
                      'The last attempt’s tests hold for this one too, so only the code is worked on again.',
                  ],
              }
            : {}),
        lock: [
            'The tests are locked',
            'Whoever writes the code can’t change them. Meanwhile your checks try them without the code: they should fail.',
        ],
        [`join:${crews.length - 1}`]: [
            'Tollgate makes it one change',
            'It compares every file with the sealed copy itself. No agent puts the parts together.',
        ],
        scope: several
            ? ['Your rules hold for all of it', 'The parts together have to keep the same rules as one agent alone.']
            : ['Your rules hold for it', 'Tollgate compares every file with the sealed copy itself.'],
        verified:
            loopRules?.checks.length === 0
                ? ['Your rules ask for no check', 'So nothing tests the change before somebody reads it.']
                : [
                      several ? 'Your checks run on the whole change' : 'Your checks run on the change',
                      'In a fresh sandbox no agent touched.',
                  ],
        gate: atTheGate(several, mayDecide),
        finished:
            run.team_run_id !== null
                ? ['It joins the others', 'Tollgate puts it together with what the other agents made.']
                : [
                      requester.you ? 'You read what it found' : `${requester.name} reads what it found`,
                      'Nothing is delivered from a run like this.',
                  ],
    };
}
