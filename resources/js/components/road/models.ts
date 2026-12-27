import {
    ARCH,
    BAYS,
    EDGE,
    EXIT,
    GATE,
    HALL,
    HOST_X,
    LOT,
    type Layout,
    RIVER,
    STOP_LINE,
    WAITING,
    garageX,
} from './places';
import { LIGHT, PLAIN, Shape, WATER, WINDOW, rgb } from './shapes';

/*
 * What the road is made of. The blues are the app's own (resources/css/app.css), and amber stays
 * what it is everywhere: something that waits for a person.
 */

export const NAVY = '#13206b';
export const BLUE = '#1b2cc1';
export const LIVE = '#7692ff';
export const WHITE = '#ffffff';
export const WALL = '#f6f9ff';
export const GLASS = '#bcd0f7';
export const AMBER = '#f2b705';
export const STOP = '#b3261e';
export const LANE = '#8b9ac4';
export const POLE = '#6f7fb0';
export const SAND = '#f4dfa4';
const BAY = '#c9d5ec';

/** The ground, which looks like the page's own paper once the sun is on it. */
export const GROUND = '#e2e7e8';

/** A code host's building: its walls and its roof. */
const HOSTS: Record<string, [string, string]> = {
    github: ['#26304f', '#141c38'],
    gitlab: ['#fff3ea', '#fc6d26'],
    azure_devops: ['#eaf3ff', '#0f6cbd'],
    bitbucket: ['#eaf1ff', '#2684ff'],
};
export const hostWalls = (host: string) => HOSTS[host] ?? [WALL, '#4b5678'];

/** Where a code host's building stands, how high it is, and where its front is. */
export function building(index: number) {
    // The one before the road is low, so the trucks behind it stay in sight.
    return index === 0 ? { z: -11, high: 4.6, front: -8.77 } : { z: 11, high: 2, front: 13.23 };
}

/** Where a garage's walls end towards the road. */
export const DOOR = -7.4;

/** The street lamps, between the garages and along the way to the code hosts. */
export function lampsOf(layout: Layout): [number, number][] {
    const garages = layout.garages.map((_, index) => garageX(index, layout.garages.length));
    const beside = garages.length === 0 ? [-18, -9, 0] : [garages[0] - 3.4, ...garages.map((x) => x + 3.4)];
    return [
        ...beside.filter((x, index) => index === 0 || x - beside[index - 1] > 3).map((x): [number, number] => [x, -4]),
        [14.5, -4.4],
        [27.6, 4.2],
        [36, 4.2],
        [HOST_X + 5.6, -4],
    ];
}

/** Everything that stands still. */
export function land(layout: Layout, colors: string[]): Shape {
    const s = new Shape();
    ground(s, RIVER, GATE);
    stopLine(s, STOP_LINE);
    layout.garages.forEach((_, index) => garage(s, garageX(index, layout.garages.length), colors[index]));
    for (const x of BAYS) sandbox(s, x);
    rules(s, ARCH);
    hall(s, HALL);
    gate(s, GATE);
    waitingBays(s);
    turnedBack(s, EXIT, LOT, [-4.95, -1.65, 1.65, 4.95]);
    layout.hosts.forEach((host, index) => codeHost(s, host, index, HOST_X));
    for (const [x, z] of lampsOf(layout)) lamp(s, x, z);
    for (const [x, z, k] of trees) tree(s, x, z, k);
    return s;
}

/** The ground and the road, with the bridge that carries it over a river. */
export function ground(s: Shape, river: readonly [number, number] | null, gate: number | null) {
    if (river) {
        const [west, east] = river;
        s.floor(-150, -150, west, 150, 0, GROUND).floor(east, -150, 190, 150, 0, GROUND);
        s.floor(west, -150, east, 150, -1.5, '#5b7cf2', WATER);
        s.quad([west, -1.5, 150], [west, -1.5, -150], [west, 0, -150], [west, 0, 150], rgb('#b7c7e6'));
        s.quad([east, -1.5, -150], [east, -1.5, 150], [east, 0, 150], [east, 0, -150], rgb('#b7c7e6'));
    } else {
        s.floor(-150, -150, 190, 150, 0, GROUND);
    }
    s.floor(-150, -EDGE, 190, EDGE, 0.03, LANE);
    for (const z of [-EDGE, EDGE]) s.box(20, 0, z, 340, 0.14, 0.22, '#f7faff');
    for (let x = -60; x < (river ? river[1] + 55.3 : 90); x += 3) {
        if (gate === null || Math.abs(x + 0.8 - gate) > 3.4) s.floor(x, -0.09, x + 1.6, 0.09, 0.06, '#f7faff');
    }
    if (!river) return;
    const [west, east] = river;
    const middle = (west + east) / 2;
    s.box(middle, -0.7, 0, east - west + 1.4, 0.7, EDGE * 2 + 1, '#c3d0ea');
    for (const z of [-EDGE - 0.3, EDGE + 0.3]) {
        s.box(middle, 0.75, z, east - west + 1.4, 0.16, 0.2, BLUE);
        for (let x = west - 0.4; x <= east + 0.5; x += 1.56) s.box(x, 0, z, 0.16, 0.8, 0.16, BLUE);
        for (const x of [west + 1.9, east - 1.9]) s.box(x, -1.5, z * 0.75, 0.9, 1, 0.9, '#a9b9de');
    }
}

/** The line in front of a truck that stands at `x`. */
export const stopLine = (s: Shape, x: number) => s.floor(x + 2.25, 0.1, x + 2.5, EDGE - 0.15, 0.07, '#f7faff');

/** A project's garage, whose door faces the road. */
export function garage(s: Shape, x: number, color: string) {
    const z = DOOR - 3;
    s.floor(x - 1.7, DOOR, x + 1.7, -EDGE, 0.03, LANE);
    s.box(x, 0, z, 6, 3, 6, WALL).gable(x, 3, z, 6.7, 1.7, 6.7, color, WALL);
    s.box(x, 0, DOOR + 0.02, 3.4, 2.6, 0.1, NAVY).box(x, 2.2, DOOR + 0.05, 3.2, 0.4, 0.16, '#cfdcf5');
    for (const side of [-2.35, 2.35]) s.box(x + side, 1.1, DOOR + 0.01, 0.7, 0.8, 0.08, GLASS, WINDOW);
}

/** Lays the floor of a yard, `near` to `far` from the middle of the road. `side` is -1 beyond the road. */
export const yardFloor =
    (s: Shape, x: number, side: 1 | -1) => (half: number, near: number, far: number, y: number, hex: string) =>
        s.floor(x - half, Math.min(near * side, far * side), x + half, Math.max(near * side, far * side), y, hex);

/** A sandbox: an agent works on its own copy there, inside low walls. `side` is -1 beyond the road. */
export function sandbox(s: Shape, x: number, side: 1 | -1 = 1) {
    const floor = yardFloor(s, x, side);
    floor(1.6, EDGE, 5.2, 0.03, LANE);
    floor(2.75, 5.2, 13, 0.05, SAND);
    for (const by of [-2.86, 2.86]) s.box(x + by, 0, 9.1 * side, 0.24, 0.6, 8, WHITE);
    s.box(x, 0, 13.05 * side, 5.96, 0.6, 0.24, WHITE);
    for (const by of [-2.2, 2.2]) s.box(x + by, 0, 5.15 * side, 1.26, 0.6, 0.24, WHITE);
}

/** The arch that compares every file with the rules. */
export function rules(s: Shape, x: number) {
    for (const z of [-EDGE - 0.5, EDGE + 0.5]) s.box(x, 0, z, 0.7, 4.3, 0.5, BLUE);
    s.box(x, 4.3, 0, 0.9, 0.8, EDGE * 2 + 1.5, BLUE);
}

/** The hall where the checks run, open at both ends and to the front. */
export function hall(s: Shape, middle: number) {
    s.box(middle, 0, -EDGE - 0.55, 6.6, 4, 0.5, WALL);
    for (const x of [middle - 3, middle + 3]) s.box(x, 0, EDGE + 0.6, 0.45, 4, 0.45, WALL);
    s.box(middle, 4, -2.1, 7.2, 0.45, 4.2, BLUE).box(middle, 4, EDGE + 0.6, 7.2, 0.7, 0.6, BLUE);
    for (const x of [middle - 3.3, middle + 3.3]) s.box(x, 4, 0.9, 0.5, 0.45, 5, BLUE);
    for (const x of [-2, 0, 2]) s.box(middle + x, 2.2, -EDGE - 0.27, 1.1, 0.9, 0.08, GLASS, WINDOW);
}

/** The gate: a canopy over both lanes, and a booth for the person who decides. */
export function gate(s: Shape, middle: number) {
    for (const z of [-EDGE - 0.7, EDGE + 0.7]) {
        for (const x of [middle - 1, middle + 1]) s.box(x, 0, z, 0.35, 5, 0.35, WHITE);
    }
    s.box(middle, 5, 0, 3.6, 1, EDGE * 2 + 3, BLUE).box(middle, 6, 0, 3, 0.12, EDGE * 2 + 2.4, '#2f43dd');
    const [x, z] = [middle - 0.2, EDGE + 2.5];
    s.box(x, 0, z, 2.4, 1.1, 2, WHITE).box(x, 1.1, z, 2.2, 1.1, 1.8, GLASS, WINDOW);
    s.box(x, 2.2, z, 2.8, 0.25, 2.4, AMBER);
    for (const side of [-EDGE - 0.1, EDGE + 0.1]) s.box(middle - 1.7, 0, side, 0.5, 1.15, 0.5, NAVY);
}

/** Bays beside the road, for what waits at the gate when the lane is full. */
function waitingBays(s: Shape) {
    const { west, north, east, xs } = WAITING;
    s.floor(west, north, east, -EDGE, 0.03, BAY);
    for (const x of [xs[0] + 1.65, ...xs.map((x) => x - 1.65)]) {
        s.floor(x - 0.07, north + 0.3, x + 0.07, -EDGE - 0.3, 0.05, WHITE);
    }
}

/** The lot for what a rule, a check or a person stopped, which trucks reach at `exit`. */
export function turnedBack(
    s: Shape,
    exit: number,
    { west, north, east, south, x: middle, drive }: typeof LOT,
    lines: number[],
) {
    s.floor(exit - 1.4, EDGE, exit + 1.4, drive + 1.5, 0.03, LANE);
    s.floor(exit - 1.4, drive - 1.2, east, north, 0.03, LANE);
    s.floor(west, north, east, south, 0.04, BAY);
    for (const by of lines) {
        s.floor(middle + by - 0.08, north + 0.3, middle + by + 0.08, south - 0.3, 0.07, WHITE);
        s.tube(middle + by, 0, north, 0.26, 0.62, STOP, { top: 0.04, sides: 10 });
        s.tube(middle + by, 0.2, north, 0.2, 0.14, WHITE, { top: 0.15, sides: 10 });
    }
}

export function codeHost(s: Shape, host: string, index: number, x: number) {
    const { z, high } = building(index);
    const [walls, roof] = hostWalls(host);
    s.box(x, 0, z, 9.6, high, 4.4, walls).box(x, high, z, 10.2, 0.4, 5, roof);
    if (index === 0) {
        for (const side of [-3.5, 3.5]) {
            for (const y of [1.1, 2.7]) s.box(x + side, y, z + 2.23, 1.3, 0.95, 0.08, GLASS, WINDOW);
        }
    }
    const [near, far] = index === 0 ? [-EDGE, -7.6] : [EDGE, 7.6];
    s.floor(x - 5.3, Math.min(near, far), x + 5.3, Math.max(near, far), 0.03, '#aebde0');
    for (const by of [-5.25, -1.75, 1.75, 5.25]) {
        const [from, to] = [near + Math.sign(near) * 0.3, far];
        s.floor(x + by - 0.07, Math.min(from, to), x + by + 0.07, Math.max(from, to), 0.05, WHITE);
    }
}

export function lamp(s: Shape, x: number, z: number) {
    const over = z < 0 ? 1 : -1;
    s.tube(x, 0, z, 0.09, 4.6, POLE, { sides: 8 }).box(x, 4.55, z + 0.45 * over, 0.24, 0.12, 1.1, POLE);
    s.box(x, 4.45, z + 0.75 * over, 0.34, 0.1, 0.5, '#ffe9ad', LIGHT);
}

const trees: [number, number, number][] = [
    [-24.6, -8, 1.2],
    [-24.4, 9.4, 1.1],
    [-23.4, -14.6, 1],
    [-9.2, -16.4, 1],
    [5, -9.6, 1.25],
    [7.4, -6.8, 0.85],
    [10.4, -13.5, 1],
    [16.2, -11.6, 1.1],
    [20.6, -12.4, 1.3],
    [26.6, -10, 1],
    [21.8, 11.4, 1.2],
    [25.4, 9.6, 0.85],
    [5, 15.6, 0.9],
    [-3, 17, 1],
    [26.4, 16.4, 1.2],
    [37.4, 16.6, 1.1],
    [35.8, -12.4, 1.1],
    [49.6, -8.6, 1.2],
    [49.4, 7.4, 1],
];

export function tree(s: Shape, x: number, z: number, k: number) {
    s.tube(x, 0, z, 0.14 * k, 1.2 * k, '#8c7a63', { sides: 8 });
    s.ball(x, 2 * k, z, 1.05 * k, '#6fb59a').ball(x + 0.35 * k, 2.7 * k, z - 0.1, 0.7 * k, '#86c7ad');
}

/** A truck in its project's color, which faces along x. */
export function truck(color: string): Shape {
    const s = new Shape();
    const [c, glass, dark, z] = [rgb(color), rgb('#dbe8ff'), '#2a3563', 0.87];
    s.box(-0.1, 0.42, 0, 4.1, 0.2, 1.3, dark);
    s.box(-0.72, 0.62, 0, 2.86, 1.95, 1.84, WHITE).box(-0.72, 0.62, 0, 2.9, 0.42, 1.88, color);
    s.box(1.42, 0.5, 0, 1.2, 0.95, 1.74, color).box(2.04, 0.4, 0, 0.12, 0.22, 1.76, dark);
    s.quad([0.82, 2.05, z], [1.55, 2.05, z], [1.55, 2.05, -z], [0.82, 2.05, -z], c);
    s.quad([1.55, 2.05, z], [2.02, 1.45, z], [2.02, 1.45, -z], [1.55, 2.05, -z], glass, WINDOW);
    s.quad([0.82, 1.45, z], [2.02, 1.45, z], [1.55, 2.05, z], [0.82, 2.05, z], c);
    s.quad([0.82, 2.05, -z], [1.55, 2.05, -z], [2.02, 1.45, -z], [0.82, 1.45, -z], c);
    s.quad([0.82, 1.45, -z], [0.82, 1.45, z], [0.82, 2.05, z], [0.82, 2.05, -z], c);
    for (const side of [1, -1]) {
        s.box(1.36, 1.5, side * 0.885, 0.5, 0.36, 0.03, '#dbe8ff', WINDOW);
        s.box(2.04, 0.72, side * 0.58, 0.06, 0.2, 0.34, '#fff6d6', LIGHT);
    }
    for (const x of [-1.6, -0.85, 1.36]) {
        for (const side of [0.62, -0.92]) {
            s.tube(x, 0.4, side, 0.4, 0.3, '#1b2450', { along: 'z', sides: 14 });
            s.tube(x, 0.4, side - 0.02, 0.18, 0.34, '#c8d4ee', { along: 'z', sides: 10 });
        }
    }
    return s;
}

/** An agent. One that sleeps has its lights off. */
export function robot(color = LIVE, light = '#abd2fa', awake = true): Shape {
    const s = new Shape().box(0, 0.3, 0, 0.62, 0.72, 0.5, color).box(0, 1.08, 0, 0.72, 0.5, 0.56, WHITE);
    const of = awake ? LIGHT : PLAIN;
    s.box(0, 1.2, 0.285, 0.5, 0.22, 0.03, NAVY);
    for (const x of [-0.12, 0.12]) s.box(x, 1.25, 0.3, 0.1, 0.1, 0.03, light, of);
    s.tube(0, 1.58, 0, 0.03, 0.26, NAVY, { sides: 6 }).ball(0, 1.9, 0, 0.1, light, of);
    for (const x of [-0.2, 0.2]) s.tube(x, 0.16, -0.24, 0.17, 0.48, '#1b2450', { along: 'z', sides: 10 });
    return s;
}

/** The person at the gate, in the amber of everything that waits for one. */
export const person = () =>
    new Shape()
        .tube(0, 0, 0, 0.2, 0.75, NAVY, { sides: 12 })
        .tube(0, 0.7, 0, 0.3, 0.75, AMBER, { top: 0.24, sides: 14 })
        .ball(0, 1.72, 0, 0.27, '#d9a37c')
        .ball(0, 1.82, -0.03, 0.275, '#3b2a20', PLAIN, 0.8);

/** What an agent has put together so far. */
export const block = (hex: string) => new Shape().box(0, 0, 0, 0.72, 0.5, 0.72, hex);

export function arm(): Shape {
    const s = new Shape();
    for (let i = 0; i < 6; i++) s.box(0, -0.11, -0.25 - i * 0.5, 0.16, 0.22, 0.5, i % 2 ? NAVY : AMBER);
    return s.box(0, -0.2, 0.25, 0.3, 0.4, 0.6, NAVY).ball(0, 0, -3.05, 0.13, STOP, LIGHT);
}

export const waitsRing = (color = AMBER) => new Shape().ring(0, 0.09, 0, 2.5, 2.85, color);
export const pickedRing = () => new Shape().ring(0, 0.1, 0, 2.6, 2.85, BLUE);
export const beam = (color: string, x = ARCH) => new Shape().box(x, 0.05, 0, 0.12, 4.2, EDGE * 2, color, LIGHT);
/** The line around a place that is picked, or that the pointer is on. */
export const outline = ([x0, z0, x1, z1]: [number, number, number, number], picked: boolean, y = 0.12) =>
    new Shape().frame(x0, z0, x1, z1, y, picked ? 0.26 : 0.16, picked ? BLUE : LIVE);
