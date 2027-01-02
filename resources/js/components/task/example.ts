import type { IconName } from '../icons';
import { type Figure, type FigureKey, type Look, type Stand, looksOf } from './road';
import type { Message } from './talk';

/* A made-up task that several agents share, for somebody who wants to see how they work together. */

export const task = 'The month report leaves out its last day';

interface Player extends Figure {
    gets: string;
    gives: string;
    never: string;
}

const player = (
    key: FigureKey,
    icon: IconName,
    name: string,
    does: string,
    rows: [string, string, string],
): Player => ({
    key,
    icon,
    name,
    does,
    members: [],
    gets: rows[0],
    gives: rows[1],
    never: rows[2],
});

export const players: Player[] = [
    player('lead', 'structure', 'Planner', 'Plans the work', [
        'The task and the code, to read only.',
        'A plan: who does what. You can read it and change it before anyone starts.',
        'It can’t change a file.',
    ]),
    player('tests', 'lock', 'Tester', 'Writes the tests', [
        'The task and the old code, before there is any new code.',
        'Tests that nobody can change afterwards.',
        'It never sees the coder’s work.',
    ]),
    player('coder', 'edit', 'Coder', 'Writes the code', [
        'Its part of the plan, and the locked tests.',
        'The change.',
        'It can’t touch the tests, or anything else your rules close.',
    ]),
    player('tollgate', 'check', 'Tollgate', 'Runs your checks', [
        'The change, in a fresh copy no agent has touched.',
        'Whether it keeps your rules, and what your checks say.',
        'It takes no agent’s word for anything.',
    ]),
    player('checker', 'analyze', 'Checker', 'Looks for mistakes', [
        'The change, once your checks passed.',
        'What is wrong, or that it found nothing.',
        'It can’t change a file, and it can’t say yes for you.',
    ]),
    player('person', 'person', 'You', 'Say yes or no', [
        'The exact change, and what everyone found.',
        'A yes, a note to send it back with, or a no.',
        'Nothing goes out without you.',
    ]),
];

/** One step: the truck arrives somewhere with what the one before handed over. */
interface Beat {
    at: FigureKey;
    tag: string;
    tone?: Stand['tone'];
    /** What happens there. */
    now: string;
    by: FigureKey;
    says: string;
}

const passed = 'It keeps your rules. All 3 checks passed.';

const start: Beat[] = [
    {
        at: 'lead',
        tag: 'The task',
        now: 'The planner reads your task and the code.',
        by: 'person',
        says: 'Fix the month report. It leaves out its last day.',
    },
    {
        at: 'tests',
        tag: 'The plan',
        now: 'The tester writes the tests first.',
        by: 'lead',
        says: 'Two parts. First a test for the last day, then the fix in the report.',
    },
    {
        at: 'coder',
        tag: 'Locked tests',
        now: 'The coder makes the tests pass.',
        by: 'tests',
        says: 'Three tests. All of them fail now, so they ask for something new.',
    },
    {
        at: 'tollgate',
        tag: 'The change',
        now: 'Tollgate compares every file and runs your checks.',
        by: 'coder',
        says: 'I changed one line in the report.',
    },
    { at: 'checker', tag: 'The change', now: 'The checker looks for mistakes.', by: 'tollgate', says: passed },
];

export const stories = {
    well: {
        name: 'All goes well',
        beats: [
            ...start,
            {
                at: 'person',
                tag: 'The change',
                tone: 'you',
                now: 'It waits for your yes.',
                by: 'checker',
                says: 'I found nothing wrong.',
            },
        ],
    },
    mistake: {
        name: 'A mistake is found',
        beats: [
            ...start,
            {
                at: 'person',
                tag: '1 mistake',
                tone: 'bad',
                now: 'You read what it found, and send it back.',
                by: 'checker',
                says: 'February is still wrong in a leap year.',
            },
            {
                at: 'tests',
                tag: 'Your note',
                tone: 'you',
                now: 'The tester reads your note first, and adds a test for it.',
                by: 'person',
                says: 'Fix February too.',
            },
            {
                at: 'coder',
                tag: 'Locked tests',
                now: 'The coder goes on from the change so far.',
                by: 'tests',
                says: 'One more test, for a leap year.',
            },
            {
                at: 'tollgate',
                tag: 'The new change',
                now: 'Tollgate looks at all of it again.',
                by: 'coder',
                says: 'February is right now.',
            },
            { at: 'checker', tag: 'The new change', now: 'The checker looks once more.', by: 'tollgate', says: passed },
            {
                at: 'person',
                tag: 'The new change',
                tone: 'you',
                now: 'It waits for your yes.',
                by: 'checker',
                says: 'The mistake is gone. I found nothing else.',
            },
        ],
    },
} satisfies Record<string, { name: string; beats: Beat[] }>;

export type StoryKey = keyof typeof stories;

/** Where the truck stands at each step of a story. */
export const standsIn = (story: StoryKey): Stand[][] =>
    (stories[story].beats as Beat[]).map(({ at, tag, tone }) => [
        {
            x: (players.findIndex(({ key }) => key === at) + 0.5) / players.length,
            at,
            tag,
            ...(tone ? { tone } : {}),
        },
    ]);

/** How everyone stands at a step. */
export const looksAt = (story: StoryKey, step: number): Record<string, Look> =>
    looksOf(players, standsIn(story), step, {}, null);

const nameOf = (key: FigureKey) => players.find((one) => one.key === key)!.name;

/** What was said up to a step, the newest first. */
export const saidBy = (story: StoryKey, step: number): Message[] =>
    (stories[story].beats as Beat[])
        .slice(0, step + 1)
        .map(({ at, by, says, tone }, index) => ({
            key: `${story}:${index}`,
            by,
            from: nameOf(by),
            to: nameOf(at),
            says,
            own: false,
            bad: tone === 'bad',
        }))
        .reverse();
