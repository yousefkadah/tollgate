import { describe, expect, it } from 'vite-plus/test';

import type { RunStep } from '../types';
import { groupFor, whereItIs } from './progress';

const steps = (...keys: string[]): RunStep[] =>
    keys.map((key, index) => ({
        key,
        label: key,
        state: index === keys.length - 1 ? 'current' : 'done',
        at: null,
    }));

describe('where a run is', () => {
    const running = { status: 'running' } as const;

    it('says who is at work', () => {
        expect(whereItIs(running, steps('sealed', 'agent'))).toBe('Agent at work');
        expect(whereItIs(running, steps('sealed', 'plan'))).toBe('The lead plans');
        expect(whereItIs(running, steps('sealed', 'plan', 'agent'))).toBe('Agents at work');
        expect(whereItIs(running, steps('sealed', 'tests'))).toBe('One agent writes the tests');
        expect(whereItIs(running, steps('sealed', 'tests', 'agent'))).toBe('Another agent writes the code');
    });

    it('says when a person has to start their Claude Code, whatever is next', () => {
        for (const next of ['plan', 'tests', 'agent']) {
            expect(whereItIs(running, steps('sealed', next), true)).toBe('Claude Code waits for a person');
        }
        expect(whereItIs({ status: 'awaiting_plan' }, steps('sealed', 'plan'), true)).toBe(
            'The plan waits for a person',
        );
        const run = { ...running, id: 7 };
        expect([groupFor(run, []), groupFor(run, [7])]).toEqual(['in_progress', 'awaiting_approval']);
    });
});
