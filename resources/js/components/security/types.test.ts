import { describe, expect, it } from 'vite-plus/test';

import { type Point, because, fixes, sorted, standing } from './types';

const point = (key: string, more: Partial<Point> = {}): Point => ({
    key,
    title: `Title of ${key}`,
    detail: `Detail of ${key}`,
    weight: 'medium',
    ...more,
});

describe('a security list', () => {
    it('shows what is open first, and the heaviest of those before the others', () => {
        const all = [
            point('met', { state: 'met', weight: 'critical' }),
            point('nobody', { state: 'unanswered' }),
            point('light', { state: 'open', weight: 'medium' }),
            point('none', { state: 'not_relevant' }),
            point('heavy', { state: 'open', weight: 'critical' }),
        ];
        expect(sorted(all).map(({ key }) => key)).toEqual(['heavy', 'light', 'nobody', 'met', 'none']);
        expect(standing(all)).toBe('2 open, 1 not answered, 1 met, 1 not about this');
    });

    it('keeps its order while nobody looked', () => {
        const all = [point('b'), point('a', { weight: 'critical' })];
        expect(sorted(all).map(({ key }) => key)).toEqual(['b', 'a']);
        expect(standing(all)).toBe('');
    });

    it('says why a run is about it', () => {
        expect(because({ how: 'task', word: 'login' })).toBe('the task says “login”');
        expect(because({ how: 'change', path: 'src/lib.rs', word: 'password' })).toBe(
            'the change adds “password” to src/lib.rs',
        );
        expect(because({ how: 'change', path: 'src/login.rs' })).toBe('the change touches src/login.rs');
        expect(because({ how: 'earlier' })).toBe('the attempt before was about it');
    });

    it('turns what is open into notes for the agent, no longer than notes may be', () => {
        const open = [
            point('one', { fix: 'Count them.', places: [{ path: 'src/lib.rs', line: 2 }] }),
            point('two', { fix: null, places: [] }),
        ];
        expect(fixes(open)).toBe(
            'The security check left these points open. Fix them:\n- Title of one: Count them. (src/lib.rs:2)\n- Title of two: Detail of two',
        );
        expect(fixes([point('long', { fix: 'x'.repeat(9000) })])).toHaveLength(4000);
    });
});
