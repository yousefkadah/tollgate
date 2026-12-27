import { describe, expect, it } from 'vite-plus/test';

import { type Making, type Proof, type Thing, headline, rows, sorted, stages, verdict } from './words';

const thing = (did: string, right: boolean | null = true, got = 'something'): Thing => ({
    did,
    got,
    should: 'something',
    right,
});

const proof = (more: Partial<Proof> = {}): Proof => ({
    by: 'claude-code-local',
    at: '2026-12-27T12:00:00Z',
    verdict: 'gone',
    no_proof: null,
    trouble: null,
    shows: 'It adds.',
    not_checked: 'Other sums.',
    script: 'true',
    isolated: true,
    before: null,
    after: null,
    ...more,
});

describe('what a proof comes to', () => {
    it('calls a bug gone only when the proof says so', () => {
        const titles = (['gone', 'still_there', 'unclear', 'not_shown'] as const).map((came) => {
            const said = verdict(proof({ verdict: came }));
            return [said.tone, said.title];
        });
        expect(titles).toEqual([
            ['good', 'The bug is gone'],
            ['bad', 'The bug is still there'],
            ['warn', 'Nobody can tell whether the bug is gone'],
            ['quiet', 'The steps didn’t show the bug'],
        ]);
    });

    it('says why there is none, and that the change is no worse for it', () => {
        const none = verdict(proof({ verdict: null, no_proof: 'its answer holds no steps' }));
        expect(none.tone).toBe('quiet');
        expect(none.text).toBe('Its answer holds no steps. That says nothing about this change.');
        const cannot = verdict(proof({ verdict: null, no_proof: 'It needs a real phone.' }));
        expect(cannot.text).toBe('It needs a real phone. That says nothing about this change.');
    });
});

describe('what was tried, side by side', () => {
    it('puts the same thing on one row', () => {
        const [list, one] = [thing('Opened the list', false), thing('Opened one')];
        const now = [thing('Opened one'), thing('Opened the list')];
        expect(rows([list, one], now).map((row) => [row.old?.did, row.new?.did])).toEqual([
            ['Opened the list', 'Opened the list'],
            ['Opened one', 'Opened one'],
        ]);
    });

    it('goes by the order when a word was made up anew', () => {
        const pairs = rows(
            [thing('Paid order 17', false), thing('Logged in')],
            [thing('Paid order 18'), thing('Logged in')],
        );
        expect(pairs.map((row) => [row.old?.did, row.new?.did])).toEqual([
            ['Paid order 17', 'Paid order 18'],
            ['Logged in', 'Logged in'],
        ]);
    });

    it('never makes up what wasn’t tried', () => {
        const fewer = rows([thing('A'), thing('B'), thing('C')], [thing('A'), thing('D')]);
        expect(fewer.map((row) => [row.old?.did, row.new?.did])).toEqual([
            ['A', 'A'],
            ['B', undefined],
            ['C', undefined],
            [undefined, 'D'],
        ]);
        expect(rows([thing('A')], [])).toEqual([{ old: thing('A'), new: null }]);
    });

    it('folds only what was right all along, and only when there is much', () => {
        const right = Array.from({ length: 6 }, (_, index) => thing(`Fine ${index}`));
        expect(sorted(rows(right, right)).right).toEqual([]);
        const before = [...right, thing('The bug', false), thing('Unsaid', null)];
        const after = [...right, thing('The bug'), thing('Unsaid')];
        const { shown, right: folded } = sorted(rows(before, after));
        expect(shown.map((row) => row.old?.did)).toEqual(['The bug', 'Unsaid']);
        expect(folded).toHaveLength(6);
        // One that broke with the change is never folded.
        const broke = sorted(rows([...right, thing('Broke')], [...right, thing('Broke', false)]));
        expect(broke.shown.map((row) => row.old?.did)).toEqual(['Broke']);
    });
});

describe('a proof that is being made', () => {
    const making = (doing: Making['doing'], again = false): Making => ({ doing, again, seconds: 5 });

    it('says what goes on', () => {
        expect(headline(making('writing'))).toBe('Claude writes steps that show the bug');
        expect(headline(making('writing', true))).toBe('The first steps were no use, so Claude writes others');
        expect(headline(making('new_code'))).toContain('The bug showed');
        expect(stages(making('old_code')).map((stage) => stage.state)).toEqual(['done', 'current', 'waiting']);
    });
});
