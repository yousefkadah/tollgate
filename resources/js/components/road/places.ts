import type { RoadRun, Station } from './runs';
import { type Ray, meets } from './shapes';

/*
 * The road runs from west to east: x grows towards the code host, z towards the person looking.
 * What stands where is here, so the drawing, the trucks and the clicks agree.
 */

/** The middle of the lane towards the code host, and of the one back. */
export const EAST = 1.35;
export const WEST = -1.35;
/** How far the road reaches from its middle. */
export const EDGE = 3;

export const BAYS = [-18.9, -12.6, -6.3, 0];
export const ARCH = 4.4;
export const HALL = 10.7;
export const STOP_LINE = 21.7;
export const GATE = 25.8;
/** Beside the road before the gate, for what waits when the lane is full. */
export const WAITING = { west: 14.8, north: -8, east: 24.7, xs: [23.05, 19.75, 16.45] };
export const RIVER = [28.9, 34.7] as const;
export const HOST_X = 41.6;
/** Between the arch and the hall, trucks that are turned back leave the road. */
export const EXIT = 6.1;
export const LOT = { west: 7.6, north: 6.9, east: 17.6, south: 12.9, x: 12.6, drive: 5.4 };
/** The most garages and code hosts there is room for. */
export const MOST_GARAGES = 4;
export const MOST_HOSTS = 2;

/** Which way a truck faces, as an angle around the vertical. */
const TO_EAST = 0;
const TO_ROAD_FROM_NORTH = Math.PI / 2;
const NOSE_SOUTH = Math.PI / 2;
const NOSE_NORTH = -Math.PI / 2;

export interface Spot {
    /** Which one it is, such as `sandbox:2`. */
    key: string;
    x: number;
    z: number;
    turn: number;
    /** How a truck leaves it: along the lane, out of a side forwards, or out of a side backwards. */
    leaves: 'lane' | 'forwards' | 'backwards';
    /** Where a truck leaves the lane for it, and how far it then drives, when that isn't in front of it. */
    by?: [number, number];
}

export interface Layout {
    /** The projects with a garage, from the west. */
    garages: number[];
    /** How many projects have none. */
    otherProjects: number;
    /** The code hosts with a building: the first north of the road, the second south of it. */
    hosts: string[];
}

/** The projects that need room most get a garage: those with runs, then in their own order. */
export function layoutOf(projects: number[], hosts: string[], runs: RoadRun[]): Layout {
    const busy = (id: number) => runs.some((run) => run.project === id);
    const chosen = [...projects.filter(busy), ...projects.filter((id) => !busy(id))].slice(0, MOST_GARAGES);
    return {
        garages: projects.filter((id) => chosen.includes(id)),
        otherProjects: projects.length - chosen.length,
        hosts: (hosts.length > 0 ? hosts : ['local']).slice(0, MOST_HOSTS),
    };
}

/** Where the garages stand: spread over the length of the sandboxes. */
export function garageX(index: number, of: number): number {
    const [first, last] = [BAYS[0], BAYS[BAYS.length - 1]];
    return of === 1 ? (first + last) / 2 : first + ((last - first) * index) / (of - 1);
}

/** The spots at `station`, the ones to fill first in front. */
export function spotsAt(station: Station, layout: Layout, of: Pick<RoadRun, 'project' | 'delivered'>): Spot[] {
    const lane = (key: string, xs: number[]): Spot[] =>
        xs.map((x, index) => ({ key: `${key}:${index}`, x, z: EAST, turn: TO_EAST, leaves: 'lane' }));
    switch (station) {
        case 'project': {
            const garage = layout.garages.indexOf(of.project);
            if (garage === -1) return [];
            const x = garageX(garage, layout.garages.length);
            return [{ key: `project:${of.project}`, x, z: -5.2, turn: TO_ROAD_FROM_NORTH, leaves: 'forwards' }];
        }
        case 'sandbox':
            return BAYS.map((x, index) => ({
                key: `sandbox:${index}`,
                x,
                z: 8.3,
                turn: NOSE_SOUTH,
                leaves: 'backwards',
            }));
        case 'rules':
            return lane('rules', [ARCH - 2.9]);
        case 'checks':
            return lane('checks', [HALL + 2.2, HALL - 2.2]);
        case 'gate':
            return [
                ...lane('gate', [STOP_LINE, STOP_LINE - 4.4]),
                ...WAITING.xs.map((x, index): Spot => ({
                    key: `gate:${index + 2}`,
                    x,
                    z: -5.2,
                    turn: NOSE_NORTH,
                    leaves: 'backwards',
                })),
            ];
        case 'bridge':
            return lane('bridge', [(RIVER[0] + RIVER[1]) / 2]);
        case 'host': {
            const host = hostOf(of, layout);
            const north = host === 0;
            return [0, -3.5, 3.5].map((by, index) => ({
                key: `host:${host}:${index}`,
                x: HOST_X + by,
                z: north ? -5.2 : 5.2,
                turn: north ? NOSE_NORTH : NOSE_SOUTH,
                leaves: 'backwards',
            }));
        }
        case 'back':
            return [0, -3.3, 3.3].map((by, index) => ({
                key: `back:${index}`,
                x: LOT.x + by,
                z: 9.8,
                turn: NOSE_SOUTH,
                leaves: 'backwards',
                by: [EXIT, LOT.drive],
            }));
    }
}

/** Which building a delivered run stands at. One on a host without a building stands at the last. */
function hostOf(run: Pick<RoadRun, 'delivered'>, layout: Layout): number {
    const at = layout.hosts.indexOf(run.delivered?.provider ?? 'local');
    return at === -1 ? layout.hosts.length - 1 : at;
}

/** Inside its garage, where a run that is new on the road comes from. */
export function inside(project: number, layout: Layout): Spot | null {
    const garage = layout.garages.indexOf(project);
    if (garage === -1) return null;
    const x = garageX(garage, layout.garages.length);
    return { key: `inside:${project}`, x, z: -10.2, turn: TO_ROAD_FROM_NORTH, leaves: 'forwards' };
}

/**
 * Gives each run a spot at its station. One that stays where it was keeps its spot, so nothing
 * moves without a reason. Runs that find no room are left out: the place says how many there are.
 */
export function place(runs: RoadRun[], layout: Layout, before: ReadonlyMap<number, Spot>): Map<number, Spot> {
    const placed = new Map<number, Spot>();
    const taken = new Set<string>();
    const inLine = (station: Station) => station === 'gate' || station === 'checks';
    for (const run of runs) {
        const old = before.get(run.id);
        // A queue closes up, so in one nobody keeps a spot further back than there is room for.
        if (!old || (inLine(run.station) && old.leaves === 'lane')) continue;
        const same = spotsAt(run.station, layout, run).find((spot) => spot.key === old.key);
        if (same && !taken.has(same.key)) {
            placed.set(run.id, same);
            taken.add(same.key);
        }
    }
    // Whoever came first stands in front.
    const first = [...runs].sort((a, b) => a.since.localeCompare(b.since) || a.id - b.id);
    // What was turned back or delivered last is worth seeing, not what was first.
    const last = [...first].reverse();
    for (const run of [
        ...first.filter((run) => run.station !== 'back' && run.station !== 'host'),
        ...last.filter((run) => run.station === 'back' || run.station === 'host'),
    ]) {
        if (placed.has(run.id)) continue;
        const free = spotsAt(run.station, layout, run).find((spot) => !taken.has(spot.key));
        if (!free) continue;
        placed.set(run.id, free);
        taken.add(free.key);
    }
    return placed;
}

/** Something on the road a person can pick, other than a run. */
export type PlaceKey =
    | 'sandboxes'
    | 'rules'
    | 'checks'
    | 'gate'
    | 'back'
    | 'projects'
    | `project:${number}`
    | `host:${number}`;

/** Something that stands on the ground: its west, north, east and south, and how high it is. */
export type Block = [number, number, number, number, number];

export interface Area {
    key: PlaceKey;
    /** The ground it takes, as west, north, east and south. */
    ground: [number, number, number, number];
    /** Where its name stands. */
    label: [number, number, number];
    /** What stands there, for a press on a wall or a roof. */
    stands?: Block[];
}

/** The room each kind of building takes, by its middle. */
export const STANDS = {
    garage: (x: number): Block[] => [[x - 3.3, -13.7, x + 3.3, -7.1, 4]],
    rules: (x: number): Block[] => [[x - 0.45, -3.75, x + 0.45, 3.75, 5.1]],
    checks: (x: number): Block[] => [[x - 3.6, -4.2, x + 3.6, 3.9, 4.5]],
    gate: (x: number): Block[] => [
        [x - 1.8, -4.5, x + 1.8, 4.5, 6.1],
        [x - 1.6, 4.5, x + 1.2, 6.7, 2.4],
    ],
    host: (x: number): Block[] => [[x - 5.1, -13.5, x + 5.1, -8.5, 5]],
};

/** The ground of every place, for clicks and for the frame around the one that is picked. */
export function areasOf(layout: Layout): Area[] {
    const garages = layout.garages.map((id, index): Area => {
        const x = garageX(index, layout.garages.length);
        const ground: Area['ground'] = [x - 3.05, -13.7, x + 3.05, -3.3];
        return { key: `project:${id}`, ground, label: [x, 5, -10.4], stands: STANDS.garage(x) };
    });
    const hosts = layout.hosts.map((_, index): Area => {
        const [north, south] = index === 0 ? [-13.4, -3.3] : [3.3, 13.4];
        const label: Area['label'] = index === 0 ? [HOST_X, 6, -12] : [HOST_X, 0, 14.4];
        const ground: Area['ground'] = [HOST_X - 5.5, north, HOST_X + 5.5, south];
        return { key: `host:${index}`, ground, label, stands: index === 0 ? STANDS.host(HOST_X) : undefined };
    });
    return [
        ...garages,
        ...hosts,
        { key: 'sandboxes', ground: [BAYS[0] - 3.2, 4.9, BAYS[3] + 3.2, 13.2], label: [-9.45, 0, 14.6] },
        { key: 'back', ground: [LOT.west, LOT.north - 0.3, LOT.east, LOT.south], label: [LOT.x, 0, 14.4] },
        { key: 'rules', ground: [ARCH - 0.8, -4, ARCH + 0.8, 4], label: [ARCH, 5.4, 0], stands: STANDS.rules(ARCH) },
        {
            key: 'checks',
            ground: [HALL - 3.6, -4, HALL + 3.6, 4.4],
            label: [HALL, 5, -4.4],
            stands: STANDS.checks(HALL),
        },
        {
            key: 'gate',
            ground: [WAITING.west - 0.1, WAITING.north - 0.4, GATE + 2.2, 6.6],
            label: [GATE, 6.6, 0],
            stands: STANDS.gate(GATE),
        },
    ];
}

/** The first thing a look into the picture meets: a building, or else the ground of a place. */
export function pressed<Of extends Pick<Area, 'ground' | 'stands'>>(areas: Of[], ray: Ray): Of | null {
    let [near, found]: [number, Of | null] = [Infinity, null];
    for (const area of areas) {
        for (const [west, north, east, south, high] of [[...area.ground, 0], ...(area.stands ?? [])]) {
            const far = meets(ray, [west, 0, north], [east, high, south]);
            if (far < near) [near, found] = [far, area];
        }
    }
    return found;
}
