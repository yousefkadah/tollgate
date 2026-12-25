import { describe, expect, it } from 'vite-plus/test';

import { Camera } from './camera';
import { BAYS, HOST_X } from './places';

const settle = (camera: Camera) => camera.move(0, true);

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
                const ground = camera.onGround(...camera.onScreen(x, 0, z))!;
                expect(ground[0]).toBeCloseTo(x, 1);
                expect(ground[1]).toBeCloseTo(z, 1);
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

    it('moves the ground with the pointer and stays on the road', () => {
        const camera = new Camera();
        camera.resize(760, 440);
        const before = camera.onGround(300, 200)!;
        camera.drag(50, 0);
        settle(camera);
        const [x, z] = camera.onGround(350, 200)!;
        expect(Math.hypot(x - before[0], z - before[1])).toBeLessThan(1.5);
        camera.drag(-100_000, 0);
        settle(camera);
        expect(camera.view.x).toBeLessThanOrEqual(45);
    });
});
