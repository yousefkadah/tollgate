import { describe, expect, it } from 'vite-plus/test';

import { Camera } from '../road/camera';
import { pressed } from '../road/places';
import { type Cast, type Member, castOf, everyone } from './cast';
import { reachOf } from './models';
import { fiveParts, part, team, told } from './madeUp';
import { type Track, areasOf, spotOf, trackOf } from './track';

const whole = { checked: true, ends: 'host' as const };
const reader = (index: number): Member => ({
    ...castOf(told()).crews[0][0],
    key: `reader:${index}`,
    role: 'reviewer',
});
const readers = (count: number) => Array.from({ length: count }, (_, index) => reader(index));
const crew = (...steps: number[]): Cast =>
    castOf(told({ run: { team: true }, more: { team: team(steps.map((step, index) => part(`p${index}`, step))) } }));

const five = castOf(told({ run: { team: true, tests_first: true }, more: { team: team(fiveParts()) } }));
const casts: Record<string, Cast> = {
    'one agent': castOf(told()),
    'one agent and four readers': { ...castOf(told()), readers: readers(4) },
    'a team with tests': { ...five, readers: readers(2) },
    'eight at once': { ...crew(1, 1, 1, 1, 1, 1, 1, 1), readers: readers(8) },
    'eight in a row': crew(1, 2, 3, 4, 5, 6, 7, 8),
};
const yard = (track: Track, key: string) => track.yards.find((one) => one.key === key)!;

describe('the road of one task', () => {
    it('goes from west to east in the order of the work', () => {
        const track = trackOf(casts['a team with tests'], whole);
        const order = [
            track.garage,
            yard(track, 'lead').x,
            track.plan!,
            yard(track, 'part:0').x,
            track.lock!,
            yard(track, 'part:1').x,
            track.joins[1]!,
            yard(track, 'part:3').x,
            track.joins[2]!,
            track.arch,
            track.hall!,
            track.desks[0].x,
            track.desks[1].x,
            track.gate!,
            track.river![0],
            track.host!,
        ];
        expect(order).toEqual([...order].sort((a, b) => a - b));
        expect(new Set(order).size).toBe(order.length);
    });

    it('has those who work at the same time across from each other', () => {
        const track = trackOf(crew(1, 1, 1, 2), whole);
        const [a, b, c, d] = ['part:0', 'part:1', 'part:2', 'part:3'].map((key) => yard(track, key));
        expect([a.north, b.north]).toEqual([false, true]);
        expect(b.x).toBe(a.x);
        expect(c.x).toBeGreaterThan(a.x);
        expect(d.x).toBeGreaterThan(track.joins[0]!);
    });

    it('has a place for everyone, and no place on another', () => {
        for (const [name, cast] of Object.entries(casts)) {
            const areas = areasOf(trackOf(cast, whole));
            for (const { key } of everyone(cast))
                expect(
                    areas.map((area) => area.key),
                    name,
                ).toContain(key);
            areas.forEach((one, index) => {
                for (const other of areas.slice(index + 1)) {
                    const [west, north, east, south] = one.ground;
                    const [w, n, e, s] = other.ground;
                    const apart = east <= w || e <= west || south <= n || s <= north;
                    expect(apart, `${name}: ${one.key} and ${other.key}`).toBe(true);
                }
            });
        }
    });

    it('is pressed where its places stand, also on a roof', () => {
        for (const [name, cast] of Object.entries(casts)) {
            const track = trackOf(cast, whole);
            const areas = areasOf(track);
            const camera = new Camera(reachOf(track));
            camera.resize(1180, 440);
            const at = (x: number, y: number, z: number) =>
                pressed(areas, camera.ray(...camera.onScreen(x, y, z)))?.key;
            for (const { key, ground, stands } of areas) {
                const [west, north, east, south, high] = stands?.[0] ?? [...ground, 0];
                expect(at((west + east) / 2, high, (north + south) / 2), `${name}: ${key}`).toBe(key);
            }
            expect(at(track.garage, 0, 40)).toBeUndefined();
        }
    });

    it('has only what the run needs', () => {
        const one = casts['one agent'];
        const alone = trackOf(one, whole);
        expect([alone.plan, alone.lock, alone.joins[0], alone.desks.length]).toEqual([null, null, null, 0]);
        const analysis = trackOf(one, { checked: false, ends: 'gate' });
        expect([analysis.hall, analysis.river, analysis.host]).toEqual([null, null, null]);
        expect(analysis.gate).not.toBeNull();
        // One agent's part ends where it is put together with the others'.
        const ofTeam = trackOf(one, { checked: false, ends: 'join' });
        expect(ofTeam.gate).toBeNull();
        expect(ofTeam.whole!).toBeGreaterThan(ofTeam.arch);
    });

    it('keeps every place in view', () => {
        for (const cast of Object.values(casts)) {
            const track = trackOf(cast, whole);
            for (const { ground } of areasOf(track)) {
                expect(ground[0]).toBeGreaterThanOrEqual(track.west);
                expect(ground[2]).toBeLessThanOrEqual(track.east);
            }
        }
    });

    it('has a truck before the arch and the gate, not under them', () => {
        const track = trackOf(casts['one agent'], whole);
        expect(spotOf(track, 'arch').x).toBeLessThan(track.arch);
        expect(spotOf(track, 'gate').x).toBeLessThan(track.gate!);
        expect(spotOf(track, 'back').z).toBeGreaterThan(6);
    });
});
