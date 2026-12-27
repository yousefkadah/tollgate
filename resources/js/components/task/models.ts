import { type Point, type Reach, fit } from '../road/camera';
import {
    BLUE,
    GLASS,
    LANE,
    LIVE,
    NAVY,
    SAND,
    STOP,
    WALL,
    WHITE,
    codeHost,
    garage,
    gate,
    ground,
    hall,
    lamp,
    robot,
    rules,
    sandbox,
    stopLine,
    tree,
    turnedBack,
    yardFloor,
} from '../road/models';
import { GAP } from '../road/labels';
import type { Land } from '../road/painter';
import { EDGE } from '../road/places';
import { LIGHT, Shape, WINDOW, rgb } from '../road/shapes';
import type { State } from './cast';
import { BEFORE_GATE, LOT, type Track, areasOf, exitOf, hangsOf } from './track';

/*
 * What only a task's road has: a yard for each agent that writes, a desk for each that reads, and
 * the places between them. The rest is the dashboard's.
 */

/** The ground a task's road takes, with some room around it. */
export const landOf = ({ west, east }: Track): Land => ({ x: (west + east) / 2, half: (east - west) / 2 + 2 });

/** What needs room over a road, in pixels: the buttons with the space above them, and a row of names. */
const BUTTONS = 54;
const NAMES = 25;
/** What stays free over what one looks at from close by, so that no name gets under the buttons. */
export const OVER = BUTTONS + 2 * NAMES;

/** All of a task's road, however long it is, with room for the buttons and for everyone's name. */
export function reachOf(track: Track): Reach {
    const { half } = landOf(track);
    const near = track.yards.filter((yard) => !yard.north).map((yard) => yard.key);
    /** What the names over a place take, or under it. */
    const names = (key: string): { up: number; down: number } => {
        switch (hangsOf(track, key)) {
            case 'stair':
                return { up: Math.ceil(track.desks.length / 2) * NAMES + GAP, down: 0 };
            case 'over':
                return { up: NAMES, down: 0 };
            default:
                // The first name of all never has to go down a row.
                return { up: 0, down: Math.min(2, near.indexOf(key) + 1) * NAMES };
        }
    };
    const points = areasOf(track).flatMap(({ key, ground: [west, north, east, south], label }): Point[] => [
        { at: label, up: BUTTONS + names(key).up, down: names(key).down },
        { at: [west, 0, south] },
        { at: [east, 0, south] },
        { at: [west, 4, north], up: BUTTONS },
        { at: [east, 4, north], up: BUTTONS },
    ]);
    // A long road is seen more from its side, so that its far end isn't too small.
    const turn = -Math.max(0.2, Math.min(0.3, 0.44 - half / 250));
    return {
        whole: (width, height) => fit(points, turn, 0.66, width, height),
        closest: Math.max(3.4, half / 11),
        west: track.west + 6,
        east: track.east - 6,
    };
}

export interface Look {
    /** The project's color. */
    color: string;
    host: string;
    /** Whether its agents work on a person's own computer, where nothing keeps them in. */
    own: boolean;
}

/** Everything that stands still on a task's road. */
export function landFor(track: Track, { color, host, own }: Look): Shape {
    const s = new Shape();
    ground(s, track.river, track.gate);
    garage(s, track.garage, color);
    for (const { x, north } of track.yards) (own ? desktop : sandbox)(s, x, north ? -1 : 1);
    for (const x of [track.plan, track.lock]) if (x !== null) portal(s, x);
    for (const x of [...track.joins, track.whole]) if (x !== null) house(s, x);
    if (track.plan !== null) s.box(track.plan, 0, EDGE + 0.1, 0.5, 1.15, 0.5, NAVY);
    rules(s, track.arch);
    const lot = { ...LOT, x: track.lot, west: track.lot - LOT.half, east: track.lot + LOT.half };
    turnedBack(s, exitOf(track), lot, [-3.3, 0, 3.3]);
    if (track.hall !== null) hall(s, track.hall);
    for (const { x, z } of track.desks) desk(s, x, z);
    if (track.gate !== null) {
        stopLine(s, track.gate - BEFORE_GATE);
        gate(s, track.gate);
    }
    if (track.host !== null) codeHost(s, host, 0, track.host);
    for (const [x, z] of lampsFor(track)) lamp(s, x, z);
    for (const [x, z, k] of treesFor(track)) tree(s, x, z, k);
    return s;
}

const RUG = '#bccdf6';

/** Where an agent works on a person's own computer: a table with a laptop on a rug, and no walls. */
function desktop(s: Shape, x: number, side: 1 | -1) {
    const floor = yardFloor(s, x, side);
    floor(1.6, EDGE, 5.2, 0.03, LANE);
    floor(2.95, 5.1, 13.2, 0.04, WHITE);
    floor(2.75, 5.3, 13, 0.05, RUG);
    s.box(x - 1.7, 0, 11.9 * side, 1.9, 0.75, 1.1, '#cdd8ee');
    s.box(x - 1.7, 0.75, 12.1 * side, 1.3, 0.05, 0.8, NAVY).box(x - 1.7, 0.8, 11.72 * side, 1.3, 0.8, 0.07, NAVY);
    s.box(x - 1.7, 0.87, 11.77 * side, 1.16, 0.64, 0.02, GLASS, WINDOW);
}

/** A narrow arch over the road, for what has to be there before the next ones start. */
function portal(s: Shape, x: number) {
    for (const z of [-EDGE - 0.45, EDGE + 0.45]) s.box(x, 0, z, 0.4, 3.5, 0.4, '#dbe4f8');
    s.box(x, 3.5, 0, 0.5, 0.75, EDGE * 2 + 1.3, LIVE);
}

/** Where what several agents made becomes one change: a house over the lane, which the trucks drive into. */
function house(s: Shape, x: number) {
    const [west, east, near, far, wall, top] = [x - 3.2, x + 3.2, 2.95, -0.2, 3, 4.5];
    const [middle, over] = [(near + far) / 2, 0.35];
    for (const z of [near, far]) s.box(x, 0, z, 6.4, wall, 0.26, WALL);
    for (const by of [-1.9, 1.9]) s.box(x + by, 1.5, near + 0.14, 1.1, 0.75, 0.06, GLASS, WINDOW);
    const [roof, gable] = [rgb(LIVE), rgb(WALL)];
    const [a, b, c, d] = [west - over, east + over, near + over, far - over];
    s.quad([a, wall, c], [b, wall, c], [b, top, middle], [a, top, middle], roof);
    s.quad([b, wall, d], [a, wall, d], [a, top, middle], [b, top, middle], roof);
    s.tri([west, wall, far], [west, wall, near], [west, top - 0.2, middle], gable);
    s.tri([east, wall, near], [east, wall, far], [east, top - 0.2, middle], gable);
}

/** Where an agent reads the change, in a fresh sandbox of its own. */
function desk(s: Shape, x: number, z: number) {
    s.floor(x - 1.4, z - 1.2, x + 1.4, z + 1.5, 0.05, SAND);
    s.box(x, 0, z + 0.55, 2.1, 0.8, 0.8, WHITE).box(x, 0.8, z + 0.5, 0.5, 0.12, 0.4, '#b9c7e6');
    s.box(x, 0.92, z + 0.55, 1.5, 1.05, 0.12, NAVY);
}

/** Where the lead draws its plan. Its near side faces the viewer. */
export const BOARD = { z: 11.1, wide: 3.6, high: 1.7, up: 0.75 };

export function board(): Shape {
    const { wide, high, up } = BOARD;
    const s = new Shape().box(0, up, 0, wide, high, 0.12, WHITE);
    for (const x of [-wide / 2 + 0.2, wide / 2 - 0.2]) s.box(x, 0, 0, 0.14, up + high, 0.2, '#b9c7e6');
    return s;
}

/** A padlock, over the tests: open while they are written, and shut from then on. */
export function padlock(shut: boolean): Shape {
    const [body, bow] = shut ? [BLUE, NAVY] : ['#c5cee3', '#8b9ac4'];
    const s = new Shape().box(0, 0, 0, 1.5, 1.2, 0.5, body).box(0, 0.35, 0.26, 0.24, 0.5, 0.04, WHITE);
    const [y, by] = shut ? [1.2, 0] : [1.55, 0.35];
    for (const x of [-0.45, 0.45]) s.box(x + by, x < 0 || shut ? y - (shut ? 0 : 0.35) : y, 0, 0.18, 0.75, 0.2, bow);
    return s.box(by, y + 0.62, 0, 1.08, 0.18, 0.2, bow);
}

/** An agent as it stands: pale until its turn comes, blue once it is done, red when it didn't work out. */
const looks: Record<State, [color: string, light: string, awake: boolean]> = {
    ahead: ['#ced7ec', '#8b9ac4', false],
    waiting: ['#abd2fa', '#dbe8ff', true],
    working: [LIVE, '#abd2fa', true],
    done: [BLUE, '#abd2fa', true],
    kept: [BLUE, '#abd2fa', true],
    failed: [STOP, '#f7c6c2', true],
    stopped: ['#8b9ac4', '#6f7fb0', false],
    nothing: ['#8b9ac4', '#6f7fb0', false],
};

export const agentIn = (state: State): Shape => robot(...looks[state]);

/** What a reader looks at. */
export const screen = (color: string) => new Shape().box(0, 0, 0, 1.36, 0.92, 0.03, color, LIGHT);

/** The street lamps, where there is room between what stands beside the road. */
export function lampsFor(track: Track): [number, number][] {
    const { garage: start, plan, lock, joins, whole, arch, hall: checks, desks, gate: person, river, host } = track;
    const houses = [...joins, whole].flatMap((x) => (x === null ? [] : [x + 3.9]));
    const north = [start - 3.6, start + 3.6, plan, lock, ...houses, arch + 1.9, checks && checks + 4.2];
    const south = [person && person + 2, river && river[1] + 1.5];
    const last = desks.length > 0 ? null : person && person - 6;
    const all: [number, number][] = [
        ...north.flatMap((x): [number, number][] => (x === null ? [] : [[x + (x === plan || x === lock ? 1 : 0), -4]])),
        ...south.flatMap((x): [number, number][] => (x === null ? [] : [[x, 4.2]])),
        ...(last === null ? [] : [[last, -4] as [number, number]]),
        ...(host === null ? [] : [[host + 5.6, -4] as [number, number]]),
    ];
    // No two of them side by side, and as many as the light can come from.
    return all
        .sort(([a], [b]) => a - b)
        .filter(([x], index, sorted) => index === 0 || x - sorted[index - 1][0] > 2.5)
        .slice(0, 12);
}

/** Trees on both sides, in no order one would notice, but always the same ones. */
export function treesFor({ west, east, river }: Track): [number, number, number][] {
    const trees: [number, number, number][] = [];
    for (let index = 0, x = west - 6; x < east + 8; index++, x += 5.7 + ((index * 37) % 5) * 0.9) {
        const wet = river !== null && x > river[0] - 1.5 && x < river[1] + 1.5;
        if (wet) continue;
        const north = index % 2 === 0;
        const by = ((index * 53) % 7) * 0.45;
        trees.push([x, north ? -16.2 - by : 17.4 + by, 0.9 + ((index * 29) % 5) * 0.09]);
    }
    return trees;
}
