import { describe, expect, it } from 'vite-plus/test';

import { choices, play, standsAt, stations, together } from './way';

const order = stations.map((station) => station.key);

describe('what happens to a lesson', () => {
    it('reaches the next agent only past the checks, the approval and the person who keeps it', () => {
        expect(play('works').map((moment) => moment.at)).toEqual(order);
        for (const { what } of choices) {
            const moments = play(what);
            const reached = moments.findIndex((moment) => moment.at === 'next');
            if (reached <= 0) continue;
            const before = moments.slice(0, reached).map((moment) => moment.at);
            expect(before, what).toEqual(['agent', 'checks', 'approve', 'keep']);
        }
    });

    it('ends where it is stopped', () => {
        expect(play('fails').at(-1)).toMatchObject({ at: 'checks', tone: 'bad' });
        expect(play('declined').at(-1)).toMatchObject({ at: 'approve', tone: 'bad' });
        expect(play('dismissed').at(-1)).toMatchObject({ at: 'keep', tone: 'bad' });
    });

    it('has a different line for each moment, so the bar below it can name them', () => {
        for (const { what } of choices) {
            const titles = play(what).map((moment) => moment.title);
            expect(new Set(titles).size, what).toBe(titles.length);
        }
    });

    it('marks the places behind it', () => {
        const moments = play('dismissed');
        expect(standsAt('agent', moments, 0)).toBe('now');
        expect(standsAt('agent', moments, 2)).toBe('passed');
        expect(standsAt('keep', moments, 9)).toBe('bad');
        expect(standsAt('next', moments, 3)).toBe('idle');
    });
});

it('adds the first attempts of several projects up', () => {
    const standing = { id: 1, name: 'shop', on: true, may_write: true, brief: '' };
    const sides = { with: { passed: 2, of: 3 }, without: { passed: 1, of: 4 } };
    expect(together([])).toEqual({ with: { passed: 0, of: 0 }, without: { passed: 0, of: 0 } });
    expect(
        together([
            { ...standing, ...sides },
            { ...standing, ...sides, id: 2 },
        ]),
    ).toEqual({
        with: { passed: 4, of: 6 },
        without: { passed: 2, of: 8 },
    });
});
