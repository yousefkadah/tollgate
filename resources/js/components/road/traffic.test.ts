import { describe, expect, it } from 'vite-plus/test';

import { Camera } from './camera';
import { type Layout, type Spot, areasOf, garageX, inside, layoutOf, place, pressed, spotsAt } from './places';
import type { RoadRun, Station } from './runs';
import { Fleet, wayBetween } from './traffic';

const run = (id: number, station: Station, more: Partial<RoadRun> = {}): RoadRun => ({
    id,
    title: `Run ${id}`,
    project: 1,
    agent: 'claude-code',
    attempt: 1,
    status: 'running',
    station,
    says: '',
    since: `2026-12-25T10:${String(id).padStart(2, '0')}:00Z`,
    yours: false,
    files: null,
    usually: null,
    left: null,
    stopped: null,
    delivered: null,
    ...more,
});
const layout: Layout = { garages: [1, 2], otherProjects: 0, hosts: ['github'] };
const keys = (spots: Map<number, Spot>) => Object.fromEntries([...spots].map(([id, spot]) => [id, spot.key]));
const stations: Station[] = ['project', 'sandbox', 'rules', 'checks', 'gate', 'bridge', 'host', 'back'];

describe('the garages', () => {
    it('go to the projects with runs first, in the projects’ own order', () => {
        const busy = [run(1, 'sandbox', { project: 9 }), run(2, 'gate', { project: 5 })];
        const at = layoutOf([1, 2, 3, 4, 5, 9], ['github', 'gitlab', 'local'], busy);
        expect(at).toEqual({ garages: [1, 2, 5, 9], otherProjects: 2, hosts: ['github', 'gitlab'] });
    });

    it('leave a place for what is delivered even with nothing connected', () => {
        expect(layoutOf([], [], []).hosts).toEqual(['local']);
    });
});

describe('where runs stand', () => {
    it('is each spot once, and the first one waiting is in front at the gate', () => {
        const at = place([run(5, 'gate'), run(3, 'gate'), run(8, 'sandbox'), run(9, 'sandbox')], layout, new Map());
        expect(keys(at)).toEqual({ 3: 'gate:0', 5: 'gate:1', 8: 'sandbox:0', 9: 'sandbox:1' });
    });

    it('stays the same while the run does', () => {
        const before = place([run(8, 'sandbox'), run(9, 'sandbox')], layout, new Map());
        const after = place([run(9, 'sandbox'), run(12, 'sandbox')], layout, before);
        expect(keys(after)).toEqual({ 9: 'sandbox:1', 12: 'sandbox:0' });
    });

    it('moves up in the queue when the first one goes', () => {
        const before = place([run(3, 'gate'), run(5, 'gate')], layout, new Map());
        expect(keys(place([run(5, 'gate')], layout, before))).toEqual({ 5: 'gate:0' });
    });

    it('is a bay beside the road when the lane at the gate is full, and it stays there', () => {
        const waiting = [1, 2, 3, 4, 5, 6].map((id) => run(id, 'gate'));
        const before = place(waiting, layout, new Map());
        expect(keys(before)).toEqual({ 1: 'gate:0', 2: 'gate:1', 3: 'gate:2', 4: 'gate:3', 5: 'gate:4' });
        const after = place(waiting.slice(1), layout, before);
        expect(keys(after)).toEqual({ 2: 'gate:0', 3: 'gate:2', 4: 'gate:3', 5: 'gate:4', 6: 'gate:1' });
    });

    it('is nowhere when there is no room, and the latest are shown of what is over', () => {
        const many = Array.from({ length: 6 }, (_, index) => run(index + 1, 'back'));
        expect(Object.keys(keys(place(many, layout, new Map())))).toEqual(['4', '5', '6']);
        expect(place([run(1, 'project', { project: 77 })], layout, new Map()).size).toBe(0);
    });
});

describe('a press on the road', () => {
    const areas = areasOf(layout);
    const camera = new Camera();
    camera.resize(1180, 440);
    const at = (x: number, y: number, z: number) => pressed(areas, camera.ray(...camera.onScreen(x, y, z)))?.key;

    it('finds the place under it', () => {
        for (const { key, ground } of areas) {
            const [west, north, east, south] = ground;
            expect(at((west + east) / 2, 0, (north + south) / 2), key).toBe(key);
        }
        expect(at(31, 0, 20)).toBeUndefined();
    });

    it('finds a building by its roof and its walls', () => {
        for (const { key, stands = [] } of areas) {
            for (const [west, north, east, south, high] of stands) {
                const middle = (west + east) / 2;
                expect(at(middle, high, north + 0.1), key).toBe(key);
                expect(at(middle, high, south - 0.1), key).toBe(key);
                expect(at(middle, high / 2, south), key).toBe(key);
            }
        }
        expect(areas.filter(({ stands }) => stands).map(({ key }) => key)).toEqual(
            expect.arrayContaining(['project:1', 'host:0', 'rules', 'checks', 'gate']),
        );
    });

    it('finds a truck’s place under each of its spots', () => {
        const expected: Partial<Record<Station, string>> = {
            sandbox: 'sandboxes',
            gate: 'gate',
            checks: 'checks',
            back: 'back',
            host: 'host:0',
            project: 'project:1',
        };
        for (const [station, key] of Object.entries(expected)) {
            for (const spot of spotsAt(station as Station, layout, run(1, station as Station))) {
                expect(at(spot.x, 0, spot.z), spot.key).toBe(key);
            }
        }
    });
});

describe('the way', () => {
    it('ends at the spot from everywhere a run can come from', () => {
        const from = stations.flatMap((station) => spotsAt(station, layout, run(1, station)));
        for (const start of [...from, inside(1, layout)!]) {
            for (const end of from) {
                const legs = wayBetween(start, end, []);
                if (!legs || legs.length === 0) continue;
                const last = legs[legs.length - 1].points.at(-1)!;
                expect(last, `${start.key} to ${end.key}`).toEqual([end.x, end.z]);
                expect(legs[0].points[0]).toEqual([start.x, start.z]);
            }
        }
    });

    it('backs out of a sandbox, and passes who stands in the lane', () => {
        const [bay] = spotsAt('sandbox', layout, run(1, 'sandbox'));
        const [gate] = spotsAt('gate', layout, run(1, 'gate'));
        const free = wayBetween(bay, gate, [])!;
        expect(free.map((leg) => leg.backwards)).toEqual([true, false]);
        expect(Math.min(...free[1].points.map(([, z]) => z))).toBeGreaterThan(0);
        const passing = wayBetween(bay, gate, [12.9])!;
        expect(Math.min(...passing[1].points.map(([, z]) => z))).toBeLessThan(0);
    });

    it('goes no way back up the lane', () => {
        const [gate] = spotsAt('gate', layout, run(1, 'gate'));
        const [rules] = spotsAt('rules', layout, run(1, 'rules'));
        expect(wayBetween(gate, rules, [])).toBeNull();
    });
});

describe('the trucks', () => {
    const arrive = (fleet: Fleet) => {
        for (let tries = 0; tries < 2000; tries++) if (!fleet.drive(1 / 30)) return tries / 30;
        throw new Error('a truck never arrived');
    };

    it('stand there at once at first, and drive from then on', () => {
        const fleet = new Fleet();
        let spots = place([run(1, 'sandbox')], layout, new Map());
        fleet.send(spots, () => null);
        expect(fleet.trucks.get(1)).toMatchObject({ x: spots.get(1)!.x, z: spots.get(1)!.z, legs: [] });
        spots = place([run(1, 'gate')], layout, spots);
        fleet.send(spots, () => null);
        expect(arrive(fleet)).toBeLessThan(12);
        expect(fleet.trucks.get(1)).toMatchObject({ x: spots.get(1)!.x, z: spots.get(1)!.z, turn: 0 });
    });

    it('come out of the garage when they are new, and finish one way before the next', () => {
        const fleet = new Fleet();
        const garage = () => inside(1, layout);
        const first = place([run(1, 'sandbox')], layout, new Map());
        fleet.send(first, garage);
        expect(fleet.trucks.get(1)!.x).toBe(garageX(0, 2));
        fleet.drive(0.5);
        const then = place([run(1, 'back')], layout, first);
        fleet.send(then, garage);
        arrive(fleet);
        expect(fleet.trucks.get(1)).toMatchObject({ x: then.get(1)!.x, z: then.get(1)!.z });
    });

    it('are simply there for who asked for less motion, and gone with their run', () => {
        const fleet = new Fleet();
        fleet.send(place([run(1, 'gate')], layout, new Map()), () => inside(1, layout), true);
        expect(fleet.drive(1)).toBe(false);
        fleet.send(new Map(), () => null);
        expect(fleet.trucks.size).toBe(0);
    });
});
