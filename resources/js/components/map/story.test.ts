import { describe, expect, it } from 'vite-plus/test';

import { stepsTo, told } from '../task/madeUp';
import { tell } from './story';

const atWork = (mode: 'analyze' | 'build', route: 'anthropic' | null = null) => {
    const steps = stepsTo('agent', 'current');
    return tell(
        steps.find(({ key }) => key === 'agent')!,
        told({ run: { mode, route }, steps }),
        null,
    ).text;
};

describe('what an agent at work is said to do', () => {
    it('edits its copy, or only reads it', () => {
        expect(atWork('build')).toBe('It edits the copy inside its sandbox.');
        expect(atWork('analyze')).toBe('It only reads the copy inside its sandbox.');
        for (const mode of ['build', 'analyze'] as const) {
            expect(atWork(mode, 'anthropic')).toContain('inside its sandbox, and reaches its model only through');
        }
    });
});
