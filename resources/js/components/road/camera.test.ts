import { describe, expect, it } from 'vite-plus/test';

import { Camera, type Point, fit } from './camera';
import { BAYS, HOST_X } from './places';
import type { Ray } from './shapes';

const settle = (camera: Camera) => camera.move(0, true);
/** Where a look meets the ground. */
const ground = ({ from, way }: Ray): [number, number] => {
    const far = -from[1] / way[1];
    return [from[0] + way[0] * far, from[2] + way[2] * far];
};

describe('the view of the road', () => {
    it('finds the ground under a point of the picture again', () => {
        const camera = new Camera();
        camera.resize(760, 440);
        for (const turn of [0, 0.6, -0.9]) {
            camera.turnBy(turn);
            settle(camera);
            for (const [x, z] of [
                [0, 0],
                [-18.9, 8.3],
                [41.6, -11],
            ]) {
                const [east, south] = ground(camera.ray(...camera.onScreen(x, 0, z)));
                expect(east).toBeCloseTo(x, 1);
                expect(south).toBeCloseTo(z, 1);
            }
        }
    });

    it('shows the whole road in a card, on a wide screen and in between', () => {
        for (const [width, height] of [
            [700, 440],
            [760, 440],
            [1500, 900],
            [2200, 700],
        ]) {
            const camera = new Camera();
            camera.resize(width, height);
            for (const [x, y, z] of [
                [BAYS[0] - 3, 0, 13],
                [BAYS[0] - 3, 4, -13],
                [HOST_X + 5, 0, 5],
                [HOST_X + 5, 5, -13],
            ]) {
                const [px, py] = camera.onScreen(x, y, z);
                expect(px).toBeGreaterThan(0);
                expect(px).toBeLessThan(width);
                expect(py).toBeGreaterThan(0);
                expect(py).toBeLessThan(height);
            }
        }
    });

    it('leaves each point the room it needs, and is as near as it can be', () => {
        const corners: Point[] = [
            { at: [0, 0, 13], down: 50 },
            { at: [0, 5, -13], up: 54 },
            { at: [90, 0, 13] },
            { at: [90, 5, -13], up: 130 },
        ];
        for (const [width, height] of [
            [980, 416],
            [600, 416],
            [1600, 500],
            [343, 320],
        ]) {
            const whole = (wide: number, high: number) => fit(corners, -0.25, 0.66, wide, high);
            const camera = new Camera({ whole, closest: 4, west: 0, east: 90 });
            camera.resize(width, height);
            const left = corners.map(({ at, up = 0, down = 0 }) => {
                const [px, py] = camera.onScreen(...at);
                return [px, width - px, py - up, height - py - down];
            });
            const least = [0, 1, 2, 3].map((side) => Math.min(...left.map((room) => room[side])));
            expect(Math.min(...least)).toBeGreaterThan(0);
            // From any nearer, something would leave the picture.
            const [sides, ends] = [Math.max(least[0], least[1]), Math.max(least[2], least[3])];
            expect(Math.min(sides / width, ends / height)).toBeLessThan(0.04);
        }
    });

    it('goes to the middle of what the buttons leave free', () => {
        const camera = new Camera();
        camera.resize(343, 320);
        camera.turnBy(0.5);
        camera.goTo(12, 2, camera.zoomFor(25), 54);
        settle(camera);
        const [px, py] = camera.onScreen(12, 0, 2);
        expect(px).toBeCloseTo(343 / 2, -1);
        expect(Math.abs(py - (54 + 320) / 2)).toBeLessThan(2);
    });

    it('moves the ground with the pointer and stays on the road', () => {
        const camera = new Camera();
        camera.resize(760, 440);
        const before = ground(camera.ray(300, 200));
        camera.drag(50, 0);
        settle(camera);
        const [x, z] = ground(camera.ray(350, 200));
        expect(Math.hypot(x - before[0], z - before[1])).toBeLessThan(1.5);
        camera.drag(-100_000, 0);
        settle(camera);
        expect(camera.view.x).toBeLessThanOrEqual(45);
    });
});
