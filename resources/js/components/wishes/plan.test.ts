import { expect, test } from 'vite-plus/test';

import { asItIs, changed, corrected, partsOf, starting, toggled } from './plan';
import type { Plan } from './types';

const planned = (waits: number[][]): Plan => ({
    digest: '',
    wish: '',
    first: '',
    missing: [],
    questions: [],
    tasks: waits.map((waits_for, index) => ({
        project: index === 0 ? 'api' : 'app',
        title: `Task ${index + 1}`,
        what: '',
        done_when: [],
        keep: [],
        builds_on: [],
        waits_for,
    })),
    unchanged: [],
    by_hand: [],
    later: [{ project: 'infra', title: 'Later', what: '' }],
});

test('tasks are numbered as they will start', () => {
    const plan = planned([[], [1], [2]]);
    expect(partsOf(plan, asItIs)).toEqual([
        { number: 1, after: [] },
        { number: 2, after: [1] },
        { number: 3, after: [2] },
    ]);
    // Whoever waited for the one that is out waits for what that one waited for.
    expect(partsOf(plan, { without: [2] })).toEqual([{ number: 1, after: [] }, null, { number: 2, after: [1] }]);
    expect(partsOf(plan, { without: [1, 2] })).toEqual([null, null, { number: 1, after: [] }]);
});

test('what a yes starts and changes follows the corrections', () => {
    const plan = planned([[], [1]]);
    expect(starting(plan, asItIs)).toBe(2);
    expect(changed(plan, asItIs)).toEqual(['api', 'app']);
    const corrections = { ...asItIs, without: [1], added: [1] };
    expect(starting(plan, corrections)).toBe(2);
    expect(changed(plan, corrections)).toEqual(['app', 'infra']);
});

test('only something to say is worth another plan', () => {
    expect(corrected(asItIs)).toBe(false);
    expect(corrected({ ...asItIs, answers: ['', ''], note: '  ' })).toBe(false);
    expect(corrected({ ...asItIs, answers: ['', 'Both'] })).toBe(true);
    expect(corrected({ ...asItIs, without: [1] })).toBe(true);
    expect(corrected({ ...asItIs, note: 'Smaller' })).toBe(true);
});

test('a press takes one in, and another takes it out', () => {
    expect(toggled([1, 3], 2)).toEqual([1, 2, 3]);
    expect(toggled([1, 2, 3], 2)).toEqual([1, 3]);
});
