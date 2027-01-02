import { describe, expect, test } from 'vite-plus/test';

import { type Stop, layoutOf, shareAt } from './road';

const stops: Stop[] = ['wish', 'yes', 'waits', 'build', 'checks', 'approve', 'after', 'project'];

describe.each([
    ['a wide page', 1000],
    ['a small window', 640],
    ['a phone', 311],
])('the road on %s', (_, width) => {
    const layout = layoutOf(width, 4);

    test('has every stop of a lane behind the one before', () => {
        for (const index of layout.lanes.keys()) {
            const shares = stops.map((stop) => shareAt(layout, index, stop));
            expect(shares).toEqual([...shares].sort((a, b) => a - b));
            expect(new Set(shares).size).toBe(stops.length);
            expect(shares[0]).toBeGreaterThan(0);
            expect(shares.at(-1)).toBeLessThan(1);
        }
    });

    test('has room for its lanes and its stations', () => {
        const ys = layout.lanes.map(({ y }) => y);
        expect(ys).toEqual([...ys].sort((a, b) => a - b));
        expect(ys.at(-1)!).toBeLessThan(layout.height);
        const { build, checks, approve, project } = layout.stations;
        expect(build - layout.lanes[0].from).toBeGreaterThan(40);
        for (const room of [checks - build, approve - checks, project - approve]) expect(room).toBeGreaterThan(36);
        expect(project).toBeLessThan(width);
    });

    test('keeps the queue of a stop in order', () => {
        const queue = [0, 1, 2].map((before) => shareAt(layout, 0, 'waits', before));
        expect(queue[0]).toBeGreaterThan(queue[1]);
        expect(queue[1]).toBeGreaterThan(queue[2]);
        expect(shareAt(layout, 0, 'waits', 50)).toBe(0);
    });
});

test('a lone lane goes straight on', () => {
    const { lanes, trunk } = layoutOf(1000, 1);
    expect(lanes[0].path).not.toContain('A');
    expect(lanes[0].y).toBe(trunk.wish.y);
    expect(lanes[0].length).toBe(944);
});

test('the turns of a lane count as quarter circles', () => {
    const { lanes, trunk } = layoutOf(1000, 2);
    const away = Math.abs(lanes[0].y - trunk.yes.y);
    const bend = Math.min(26, away / 2);
    const end = 944;
    expect(lanes[0].length).toBeCloseTo(end - 2 * bend + (away - 2 * bend) + Math.PI * bend);
    expect(lanes[0].length).toBeCloseTo(lanes[1].length);
});
