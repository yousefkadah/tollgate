import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';

import type { Paper } from '../road/scene';
import { castOf } from './cast';
import { TEAM_STEPS, fiveParts, stepsTo, team, told } from './madeUp';
import { endOf, taleOf, trackFor } from './moments';
import { type Showing, TaskStage } from './TaskStage';
import { spotOf } from './track';

/** What the browser would draw next. */
let next: ((now: number) => void) | null = null;
let now = 0;

beforeEach(() => {
    [next, now] = [null, 0];
    vi.stubGlobal('window', { devicePixelRatio: 1, setTimeout: () => 0 });
    vi.stubGlobal('document', { createElement: () => ({ getContext: () => null }) });
    vi.stubGlobal('cancelAnimationFrame', () => {});
    vi.stubGlobal('requestAnimationFrame', (draw: typeof next) => {
        next = draw;
        return 1;
    });
});
afterEach(() => vi.unstubAllGlobals());

/** Draws until nothing moves any more. */
const settle = () => {
    for (let frames = 0; next; frames++) {
        if (frames > 9000) throw new Error('it never came to rest');
        const draw = next;
        next = null;
        draw((now += 1000 / 60));
    }
};

const record = told({
    run: { team: true, tests_first: true, status: 'awaiting_approval' },
    steps: stepsTo('approved', 'current', TEAM_STEPS),
    more: { team: team(fiveParts(['done', 'done', 'done', 'done']), { joined_steps: 3 }) },
});
const cast = castOf(record);
const { moments } = taleOf(record, cast);
const track = trackFor(record, cast);

/** A stage as large as on a phone, that draws on nothing. */
const phone = (calm = false) => {
    const thing = () => ({});
    const painter = { model: thing, image: thing, decal: thing, draw() {}, forget() {}, close() {} };
    const paper = { canvas: {}, painter, logo: () => null, calm, drawn() {} } as unknown as Paper;
    const stage = new TaskStage(paper, () => {});
    stage.resize(343, 320);
    const looks = { color: '#1b2cc1', host: 'github', own: false } as const;
    stage.build({ track, cast, name: 'app', agent: 'claude-code', gate: 'Your gate', ...looks });
    return stage;
};
const at = (index: number): Showing => ({ story: 'run', moments, index, on: true });

describe('a task’s road on a phone', () => {
    it('keeps the trucks in view until they stand, and says so once', () => {
        const stage = phone();
        const rests = vi.fn();
        moments.forEach(({ key }, index) => {
            stage.go(at(index), { pace: 1.6, follow: true, rests });
            if (index === 0) stage.toTrucks(25);
            settle();
            expect(rests, key).toHaveBeenCalledTimes(index + 1);
            // Of several, the middle is in view.
            const [x, z] = [...stage.fleet.trucks.values()]
                .map((truck) => [truck.x, truck.z])
                .reduce(([sumX, sumZ], [x, z], _, all) => [sumX + x / all.length, sumZ + z / all.length], [0, 0]);
            const [right, down] = stage.camera.onScreen(x, 1, z);
            expect(right, `${key}: from the left`).toBeGreaterThan(40);
            expect(right, `${key}: from the left`).toBeLessThan(303);
            expect(down, `${key}: from the top`).toBeGreaterThan(40);
            expect(down, `${key}: from the top`).toBeLessThan(300);
        });
    });

    it('has every truck there at once for whoever asked for less motion', () => {
        const stage = phone(true);
        stage.go(at(0), { pace: 1.6, follow: true, rests: () => {} });
        settle();
        const last = moments.length - 1;
        stage.go(at(last), { pace: 1.6, follow: true, rests: () => {} });
        const [{ at: there }] = endOf(moments[last]);
        const { x, z } = spotOf(track, there);
        expect(stage.fleet.trucks.get(0)).toMatchObject({ x, z, legs: [] });
    });

    it('shows a moment only once, however often it is told', () => {
        const stage = phone();
        const how = { pace: 1.6, follow: true, rests: () => {} };
        expect(stage.go(at(0), how)).toBe(true);
        expect(stage.go(at(0), how)).toBe(false);
        expect(stage.go(at(1), how)).toBe(true);
    });
});
