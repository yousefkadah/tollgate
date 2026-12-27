import type { WhatIf } from '../components/task/whatif';
import { castOf } from '../components/task/cast';
import { TEAM_STEPS, event, part, stepsTo, team, told } from '../components/task/madeUp';
import { type Moment, type Tale, endOf, taleOf } from '../components/task/moments';
import { whatIfs } from '../components/task/whatif';
import type { TeamPart } from '../types';

/* One made-up task for the website, from its start to its merge, by a team of agents. */

const minutes = (from: number, until: number): Partial<TeamPart> => ({
    state: 'done',
    since: new Date(Date.UTC(2026, 11, 1, 9, from)).toISOString(),
    until: new Date(Date.UTC(2026, 11, 1, 9, until)).toISOString(),
});

const point = (key: string, title: string) => ({
    key,
    title,
    detail: '',
    weight: 'high' as const,
    state: 'met' as const,
});

export const task = told({
    run: {
        status: 'delivered',
        ticket: 'The month report leaves out its last day.',
        team: true,
        tests_first: true,
    },
    steps: stepsTo('merged', 'done', TEAM_STEPS),
    rules: {
        checks: ['npm test'],
        retries_checks: true,
        readers: [
            { does: 'review', name: 'reviewer', agent: 'codex' },
            { does: 'security', name: null, agent: 'claude-code' },
        ],
    },
    more: {
        team: team([
            part('The tests', 1, { ...minutes(4, 9), tests: true, paths: ['tests/**'], files: 1 }),
            part('Report coder', 2, {
                ...minutes(10, 17),
                task: 'Count the last day of the month in the totals.',
                paths: ['src/report/**'],
                files: 2,
            }),
            part('Page coder', 2, {
                ...minutes(10, 15),
                task: 'Show the last day on the report’s page.',
                paths: ['src/pages/**'],
                files: 1,
            }),
        ]),
        events: [
            event('reviewed', { reviewer: 'reviewer', findings: 0, duration_ms: 95_000 }),
            event('security.checked', { duration_ms: 130_000 }),
        ],
        security: {
            topics: [
                {
                    key: 'customer_data',
                    name: 'Customer data',
                    about: '',
                    told: true,
                    found: [],
                    points: [
                        point('own', 'People see only their own customers'),
                        point('logs', 'No customer’s data in the logs'),
                        point('export', 'An export asks who wants it'),
                    ],
                },
            ],
            check: { by: 'claude-code', at: null, summary: null, why_not: null, counts: true },
            wanted: true,
            look_at: [],
            command: null,
        },
    },
});

export const cast = castOf(task);

/** What happens at each moment, for somebody who never saw Tollgate. */
export const words: Record<string, [title: string, text: string]> = {
    sealed: [
        'You describe the task',
        '“The month report leaves out its last day.” Tollgate seals the exact code the agents start from, and your rules. Whatever comes back is compared with this seal.',
    ],
    lead: [
        'The lead makes a plan',
        'One agent reads the code and splits the task into parts, each with files of its own. It can’t change anything.',
    ],
    plan: [
        'You start the plan',
        'You see who would do what, and can change it first. Starting a plan approves no code.',
    ],
    'crew:0': [
        'Another agent writes the tests',
        'It has your task and the old code, and can change nothing but tests.',
    ],
    lock: [
        'Tollgate locks the tests',
        'It tries them without the fix. One fails, so they ask for something new. From here on, no agent can change them.',
    ],
    'crew:1': [
        'Two agents write the code',
        'They work at the same time, each in its own sealed copy and on its own files. Neither sees the other.',
    ],
    'join:1': [
        'Tollgate makes it one change',
        'It compares every file with the sealed code itself. An agent’s word counts for nothing here.',
    ],
    scope: [
        'Your rules come first',
        'They say which files agents may touch, and how many. A change that breaks one stops here, before anybody reads it.',
    ],
    verified: [
        'Your own checks run',
        'On the whole change, in a fresh sandbox without internet that no agent ever touched.',
    ],
    read: [
        'Two more agents read it',
        'One looks for mistakes, the other holds it against your security lists. What they find can ask for more approvals, never for fewer.',
    ],
    gate: [
        'You approve one exact change',
        'You read it, with its risk and what the checks said. Then you type the code of its hash. Only a signed-in person can.',
    ],
    delivered: [
        'The pull request opens',
        'Tollgate works out the hash once more. It’s the same, so exactly this change goes out, with signed evidence.',
    ],
    merged: ['The change is merged', 'Two weeks later, Tollgate looks at what became of it.'],
};

/** The truck waits for a person here, though on the website nobody has to come. */
const waiting = (moment: Moment): Moment => ({
    ...moment,
    frames: [...moment.frames.slice(0, -1), endOf(moment).map((load) => ({ ...load, tone: 'you' as const }))],
});

const whole = taleOf(task, cast);
export const tale: Tale = {
    ...whole,
    moments: whole.moments.map((moment) => (['plan', 'gate'].includes(moment.key) ? waiting(moment) : moment)),
};

/** Leaving one's part ends where changing a test does, so one of the two is enough here. */
export const stories = whatIfs(task, cast).filter((story) => story.key !== 'beside');

/** What the page says of a moment of a story, or of the task itself. */
export function says(story: WhatIf | null, index: number): { title: string; text: string } {
    if (story) return story.moments[index].words ?? { title: '', text: '' };
    const [title, text] = words[tale.moments[index].key];
    return { title, text };
}
