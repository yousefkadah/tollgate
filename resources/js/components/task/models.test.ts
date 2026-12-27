import { describe, expect, it } from 'vite-plus/test';

import { Camera } from '../road/camera';
import { type Label, hung } from '../road/labels';
import { type Cast, castOf, everyone } from './cast';
import { OVER, lampsFor, landFor, reachOf, treesFor } from './models';
import { fiveParts, part, team, told } from './madeUp';
import { type Ends, areasOf, hangsOf, spotOf, trackOf } from './track';

const crew = (...steps: number[]) =>
    castOf(told({ run: { team: true }, more: { team: team(steps.map((step, index) => part(`p${index}`, step))) } }));
const casts: Cast[] = [
    castOf(told()),
    castOf(told({ run: { team: true, tests_first: true }, more: { team: team(fiveParts()) } })),
    crew(1, 1, 1, 1, 1, 1, 1, 1),
    crew(1, 2, 3, 4, 5, 6, 7, 8),
];
const tracks = casts.flatMap((cast) =>
    (['host', 'gate', 'join'] as Ends[]).map((ends) => trackOf(cast, { checked: ends === 'host', ends })),
);

describe('the land of a task', () => {
    it('is in view as a whole below the buttons, however long it is', () => {
        for (const track of tracks) {
            for (const [width, height] of [
                [900, 400],
                [1180, 416],
                [1600, 900],
            ]) {
                const camera = new Camera(reachOf(track));
                camera.resize(width, height);
                for (const { ground, label } of areasOf(track)) {
                    const [west, north, east, south] = ground;
                    for (const [x, y, z] of [
                        label,
                        [west, 0, south],
                        [east, 0, south],
                        [west, 4, north],
                        [east, 4, north],
                    ]) {
                        const [px, py] = camera.onScreen(x, y, z);
                        expect(px).toBeGreaterThan(0);
                        expect(px).toBeLessThan(width);
                        expect(py).toBeGreaterThan(z === south ? 0 : 54);
                        expect(py).toBeLessThan(height);
                    }
                }
            }
        }
    });

    it('has room for everyone’s name', () => {
        const names = ['The price with a coupon', 'The cart shows it', 'How coupons work', 'Search by name'];
        const parts = (...steps: number[]) =>
            steps.map((step, index) => part(names[index % names.length], step, { tests: index === 0 }));
        const readers = (count: number) =>
            ['Correctness', 'Wording', 'Speed', 'Style', 'Names', 'Tests', 'Money', 'Dates']
                .slice(0, count)
                .map((name) => ({ does: 'review' as const, name, agent: 'codex' }));
        for (const [steps, reads] of [
            [[1], 1],
            [[1, 2, 2, 3], 4],
            [[1, 2, 2, 2, 2], 3],
            [[1, 2, 3, 4], 5],
            [[1, 2, 2, 2, 3, 3], 8],
        ] as [number[], number][]) {
            const cast = castOf(
                told({
                    run: { team: true, tests_first: true },
                    rules: { readers: readers(reads) },
                    more: { team: team(parts(...steps)) },
                }),
            );
            const track = trackOf(cast, { checked: true, ends: 'host' });
            const areas = areasOf(track);
            for (const width of [990, 1180, 1360]) {
                const camera = new Camera(reachOf(track));
                camera.resize(width, 416);
                const labels = everyone(cast).map(({ key, name }): Label => {
                    const [x, y] = camera.onScreen(...areas.find((area) => area.key === key)!.label);
                    const half = Math.min(176, name.length * 6.6 + 36) / 2 + 2;
                    return { x, y, half, high: 25, first: true, hangs: hangsOf(track, key) };
                });
                const places = hung(labels, camera.size, [{ x: width - 137, y: 54, half: 125, high: 42 }]);
                const hidden = everyone(cast).filter((_, index) => places[index] === null);
                expect([steps, reads, width, hidden.map(({ name }) => name)]).toEqual([steps, reads, width, []]);
            }
        }
    });

    it('has room for every reader’s name on a phone, where the view is with the truck', () => {
        const reviewers = ['Correctness', 'Wording', 'Money and dates'].map((name) => ({
            does: 'review' as const,
            name,
            agent: 'codex',
        }));
        const cast = castOf(
            told({ rules: { readers: [...reviewers, { does: 'guide' as const, name: null, agent: 'codex' }] } }),
        );
        const track = trackOf(cast, { checked: true, ends: 'host' });
        const camera = new Camera(reachOf(track));
        camera.resize(343, 320);
        for (const at of ['desks', 'gate'] as const) {
            const { x, z } = spotOf(track, at);
            camera.goTo(x, z * 0.6, camera.zoomFor(25), OVER);
            camera.move(0, true);
            const labels = cast.readers.map(({ key, name }): Label => {
                const [px, py] = camera.onScreen(...areasOf(track).find((area) => area.key === key)!.label);
                return { x: px, y: py, half: (name.length * 6.6 + 40) / 2, high: 25, first: true, hangs: 'stair' };
            });
            const places = hung(labels, camera.size, [{ x: 256, y: 54, half: 77, high: 42 }]);
            // Beside the gate, the first desk can be outside the picture.
            expect(labels.filter(({ x }, index) => x > 0 && places[index] === null)).toEqual([]);
        }
    });

    it('can be looked at from close by, also on a phone', () => {
        for (const track of tracks) {
            const camera = new Camera(reachOf(track));
            camera.resize(343, 320);
            camera.goTo(track.arch, 0, camera.zoomFor(24));
            camera.move(0, true);
            const [left] = camera.onScreen(track.arch - 12, 0, 0);
            const [right] = camera.onScreen(track.arch + 12, 0, 0);
            expect(right - left).toBeGreaterThan(260);
        }
    });

    it('has no more light than there can be, and nothing stands on a place', () => {
        for (const track of tracks) {
            const areas = areasOf(track).map((area) => area.ground);
            const taken = (x: number, z: number) =>
                areas.some(([west, north, east, south]) => x > west && x < east && z > north && z < south);
            expect(lampsFor(track).length).toBeLessThanOrEqual(12);
            for (const [x, z] of treesFor(track)) expect(taken(x, z)).toBe(false);
        }
    });

    it('is drawn from whole corners', () => {
        for (const track of tracks) {
            const { corners } = landFor(track, { color: '#1b2cc1', host: 'github', own: false });
            expect(corners.length % 30).toBe(0);
            expect(corners.some(Number.isNaN)).toBe(false);
        }
    });
});
