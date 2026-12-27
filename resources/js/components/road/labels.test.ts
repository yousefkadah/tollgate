import { describe, expect, it } from 'vite-plus/test';

import { type Hung, type Label, hung } from './labels';

const picture = { width: 980, height: 416 };
const label = (x: number, y: number, more: Partial<Label> = {}): Label => ({
    x,
    y,
    half: 45,
    high: 24,
    first: false,
    hangs: 'over',
    ...more,
});
const covers = (a: Label, at: Hung, b: Label, to: Hung) =>
    Math.abs(at.x - to.x) < a.half + b.half && at.y - a.high < to.y && to.y - b.high < at.y;
const apartFrom = (labels: Label[], places: (Hung | null)[]) =>
    labels.every((one, i) =>
        labels.every((other, j) => i >= j || !places[i] || !places[j] || !covers(one, places[i], other, places[j])),
    );

describe('the names over a road', () => {
    it('hang over what they name, and none covers another', () => {
        const labels = [label(200, 200), label(230, 205), label(500, 100)];
        const places = hung(labels, picture);
        expect(places[0]).toEqual({ x: 200, y: 200, stem: 0 });
        expect(places[2]).toEqual({ x: 500, y: 100, stem: 0 });
        expect(places[1]!.y).toBeLessThan(200);
        expect(apartFrom(labels, places)).toBe(true);
    });

    it('are left out where they would be far from what they name, but never the important ones', () => {
        const crowd = [0, 1, 2, 3, 4].map((step) => label(300 + step * 4, 200));
        expect(hung(crowd, picture).filter((place) => place === null).length).toBe(2);
        const needed = crowd.map((one) => ({ ...one, first: true }));
        const places = hung(needed, picture);
        expect(places.every((place) => place !== null)).toBe(true);
        expect(apartFrom(needed, places)).toBe(true);
        // A line leads from a name that had to move to what it is about.
        expect(places.map((place) => place!.stem)).toEqual([0, 24, 48, 72, 96]);
    });

    it('stay under what stands before the road, and go further down', () => {
        const yards = [
            label(300, 300, { hangs: 'under', first: true }),
            label(340, 300, { hangs: 'under', first: true }),
        ];
        const places = hung(yards, picture);
        expect(places.map((place) => place!.y)).toEqual([324, 348]);
        expect(places.map((place) => place!.stem)).toEqual([0, 24]);
        expect(hung([label(300, 415, { hangs: 'under' })], picture)[0]!.y).toBeLessThanOrEqual(416);
    });

    it('move a little up or to a side before they go down a row', () => {
        const under = (x: number, y: number) => label(x, y, { hangs: 'under', first: true });
        // The first stands a little lower, so there is room just above it.
        const [low, next] = hung([under(300, 330), under(360, 315)], picture);
        expect(low).toEqual({ x: 300, y: 354, stem: 0 });
        expect(next).toEqual({ x: 360, y: 330, stem: 0 });
        // Or beside it, as long as the name is still under what it is about.
        const [one, other] = hung([under(300, 300), under(370, 300)], picture);
        expect(one).toEqual({ x: 300, y: 324, stem: 0 });
        expect(other).toEqual({ x: 390, y: 324, stem: 0 });
    });

    it('go up in steps from both sides over what stands close together, each with a line of its own', () => {
        for (const [count, apart, rows] of [
            [2, 26, 1],
            [4, 26, 2],
            [5, 20, 3],
            [8, 12, 4],
        ]) {
            const desks = Array.from({ length: count }, (_, place) =>
                label(600 + place * apart, 200 - place * 3, { hangs: 'stair', first: true }),
            );
            const places = hung(desks, picture);
            expect(places.every((place) => place !== null)).toBe(true);
            expect(apartFrom(desks, places)).toBe(true);
            expect(new Set(places.map((place) => place!.y)).size).toBe(rows);
            desks.forEach((desk, index) => {
                const { x, y, stem } = places[index]!;
                expect(y + stem).toBeCloseTo(desk.y, 5);
                // The line begins at the name's lower edge, and passes no other name.
                expect(Math.abs(desk.x - x)).toBeLessThan(desk.half);
                places.forEach((other, at) => {
                    if (at === index || other!.y <= y) return;
                    expect(Math.abs(other!.x - desk.x)).toBeGreaterThanOrEqual(desks[at].half);
                });
            });
        }
    });

    it('are side by side once what they are about is far enough apart', () => {
        const desks = [0, 1, 2, 3].map((place) => label(120 + place * 200, 150, { hangs: 'stair', first: true }));
        expect(new Set(hung(desks, picture).map((place) => place!.y)).size).toBe(1);
    });

    it('don’t move when what they say of an agent changes', () => {
        const names = [
            label(300, 300, { first: true }),
            label(360, 300, { first: true }),
            label(700, 90, { first: true }),
        ];
        expect(hung(names, picture)).toEqual(hung([...names], picture));
    });

    it('leave the buttons alone, and what is outside the picture', () => {
        const buttons = { x: 850, y: 54, half: 122, high: 42 };
        const [under, out] = hung([label(850, 50, { first: true }), label(1200, 90)], picture, [buttons]);
        expect(under).toBeNull();
        expect(out).toBeNull();
        expect(hung([label(850, 90)], picture, [buttons])[0]).toEqual({ x: 850, y: 90, stem: 0 });
        expect(hung([label(850, 60, { hangs: 'stair', first: true })], picture, [buttons])[0]).toBeNull();
    });
});
