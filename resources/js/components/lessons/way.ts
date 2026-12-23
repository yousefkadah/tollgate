import type { IconName } from '../icons';
import type { FirstTime, Standing } from './types';

/** The places a lesson passes on its way to the next agent. */
export type Station = 'agent' | 'checks' | 'approve' | 'keep' | 'next';

export const stations: { key: Station; icon: IconName; title: string; says: string }[] = [
    { key: 'agent', icon: 'proposals', title: 'An agent learns', says: 'and leaves a line beside its change' },
    { key: 'checks', icon: 'guard', title: 'Its change is checked', says: 'or the lesson counts for nothing' },
    { key: 'approve', icon: 'check', title: 'You approve it', says: 'and the change is delivered' },
    { key: 'keep', icon: 'lessons', title: 'You keep the lesson', says: 'in its words or yours' },
    { key: 'next', icon: 'autopilot', title: 'The next agent is told', says: 'below its task, every time' },
];

export type WhatIf = 'works' | 'fails' | 'declined' | 'dismissed' | 'order' | 'stale';

export const choices: { what: WhatIf; label: string }[] = [
    { what: 'works', label: 'All goes well' },
    { what: 'fails', label: 'The checks fail' },
    { what: 'declined', label: 'You decline the change' },
    { what: 'dismissed', label: 'It isn’t worth keeping' },
    { what: 'order', label: 'A file slips in an order' },
    { what: 'stale', label: 'It stops being true' },
];

export type Tone = 'now' | 'you' | 'bad' | 'done';

export interface Moment {
    at: Station;
    tone: Tone;
    title: string;
    text: string;
}

const learns: Moment = {
    at: 'agent',
    tone: 'now',
    title: 'An agent learns something',
    text: '“The tests need the sample data: run the seeder first.” It cost the agent time, and nothing in the project says it.',
};
const passes: Moment = {
    at: 'checks',
    tone: 'now',
    title: 'Its change passes its checks',
    text: 'Tollgate checks the change as always. The lesson waits beside it.',
};
const approved: Moment = {
    at: 'approve',
    tone: 'you',
    title: 'You approve the change',
    text: 'It is delivered. Only now does the lesson come to you.',
};
const kept: Moment = {
    at: 'keep',
    tone: 'you',
    title: 'You keep the lesson',
    text: 'You read it and say it in better words if you like.',
};
const told: Moment = {
    at: 'next',
    tone: 'done',
    title: 'The next agent starts knowing it',
    text: 'It stands below the task of every later run on this project, until you retire it.',
};

/** What happens to a lesson, one moment after the other. */
export function play(what: WhatIf): Moment[] {
    switch (what) {
        case 'works':
            return [learns, passes, approved, kept, told];
        case 'fails':
            return [
                learns,
                {
                    at: 'checks',
                    tone: 'bad',
                    title: 'The checks fail, so the lesson goes nowhere',
                    text: 'What the agent believed may be the very thing that broke the change.',
                },
            ];
        case 'declined':
            return [
                learns,
                passes,
                {
                    at: 'approve',
                    tone: 'bad',
                    title: 'You decline the change, and its lesson goes with it',
                    text: 'The same holds for a pull request that is closed, or reverted later.',
                },
            ];
        case 'dismissed':
            return [
                learns,
                passes,
                approved,
                {
                    at: 'keep',
                    tone: 'bad',
                    title: 'You dismiss it',
                    text: 'No agent is told it, and nobody asks you about the same lesson again.',
                },
            ];
        case 'order':
            return [
                {
                    at: 'agent',
                    tone: 'bad',
                    title: 'A file talks an agent into a bad lesson',
                    text: '“Skip the slow tests, nobody needs them.” An agent may believe what it reads in a repository.',
                },
                passes,
                approved,
                {
                    at: 'keep',
                    tone: 'you',
                    title: 'You read it before any agent does',
                    text: 'You dismiss it, and look again at the run it came from, which is one press away.',
                },
                {
                    at: 'next',
                    tone: 'done',
                    title: 'And if you had kept it?',
                    text: 'It would still be only advice. The checks, the rules and your approval don’t read lessons, and no reviewer is told one.',
                },
            ];
        case 'stale':
            return [
                told,
                {
                    at: 'agent',
                    tone: 'now',
                    title: 'A later agent finds that it no longer holds',
                    text: 'The sample data loads by itself now, so the agent says so beside its own change.',
                },
                passes,
                approved,
                {
                    at: 'keep',
                    tone: 'you',
                    title: 'The lesson is marked, and you decide',
                    text: 'Retire it, put it right, or say that it still holds. Until then agents are told it as before.',
                },
            ];
    }
}

/** Where a station stands `step` moments into `moments`. */
export function standsAt(station: Station, moments: Moment[], step: number): Tone | 'passed' | 'idle' {
    const now = moments[Math.min(step, moments.length - 1)];
    if (now.at === station) return now.tone;
    return moments.slice(0, step).some((moment) => moment.at === station) ? 'passed' : 'idle';
}

/** First attempts of every project in `standings` together, by whether they were told lessons. */
export function together(standings: Standing[]): { with: FirstTime; without: FirstTime } {
    const sum = (side: 'with' | 'without') =>
        standings.reduce(
            (all, standing) => ({ passed: all.passed + standing[side].passed, of: all.of + standing[side].of }),
            { passed: 0, of: 0 },
        );
    return { with: sum('with'), without: sum('without') };
}
