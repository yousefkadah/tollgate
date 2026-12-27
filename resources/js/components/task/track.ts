import type { Label } from '../road/labels';
import { type Block, EAST, STANDS, type Spot } from '../road/places';
import type { Cast } from './cast';

/*
 * The road of one task. What comes later stands further east, from the project's garage to where
 * the change goes, so who works at the same time is across the road from each other.
 */

/** Where a truck can stand. */
export type At =
    | 'inside'
    | 'garage'
    | `yard:${string}`
    | 'plan'
    | 'lock'
    | `join:${number}`
    | 'arch'
    | 'whole'
    | 'hall'
    | 'desks'
    | 'gate'
    | 'bridge'
    | 'host'
    | 'back';

/** Where a task's road ends: at the code host, at the person who reads, or where a part joins the others. */
export type Ends = 'host' | 'gate' | 'join';

export interface Yard {
    key: string;
    x: number;
    /** Whether it lies beyond the road. */
    north: boolean;
}

export interface Desk {
    key: string;
    x: number;
    z: number;
}

export interface Track {
    garage: number;
    yards: Yard[];
    /** Where the plan waits for its start. */
    plan: number | null;
    /** Where the tests are locked. */
    lock: number | null;
    /** Where what each crew made becomes one change with the rest, if there is a rest. */
    joins: (number | null)[];
    arch: number;
    /** For one part of a team's task: where it is put together with the others. */
    whole: number | null;
    hall: number | null;
    /** The lot for what is turned back, from its middle. */
    lot: number;
    desks: Desk[];
    gate: number | null;
    river: [number, number] | null;
    host: number | null;
    /** What has to be in view. */
    west: number;
    east: number;
}

/** How much of the road each thing takes, from its middle. */
const GARAGE = 3.4;
const YARD = 3.05;
const PORTAL = 1.2;
const HOUSE = 3.4;
const ARCH = 0.8;
const HALL = 3.6;
const DESK = 1.5;
/** How far a truck stands before what it has to pass. */
const BEFORE = 2.9;
/** The desks in one row, how far they are apart, and where the rows are. */
const IN_ROW = 4;
const ROWS = [-6.2, -9.6];
/** How far the second row is to the side, so that whoever looks at the road sees it between the first. */
const ASIDE = 2.4;
export const YARDS = { near: 4.9, far: 13.3 };
export const LOT = { half: 3.6, north: 6.9, south: 12.9, drive: 5.4 };
const EXIT = 1.7;

export function trackOf(cast: Cast, { checked, ends }: { checked: boolean; ends: Ends }): Track {
    const yards: Yard[] = [];
    // Everything stands east of what came before it, with some room between.
    let edge = GARAGE;
    const put = (half: number, room: number) => {
        const x = edge + room + half;
        edge = x + half;
        return x;
    };
    let plan: number | null = null;
    let lock: number | null = null;
    if (cast.lead) {
        yards.push({ key: cast.lead.key, x: put(YARD, 0.05), north: false });
        plan = put(PORTAL, 1.6);
    }
    const alone = cast.crews.flat().length === 1;
    const joins = cast.crews.map((crew) => {
        let x = 0;
        crew.forEach(({ key }, index) => {
            const north = index % 2 === 1;
            if (!north) x = put(YARD, index === 0 ? 0.5 : 0.2);
            yards.push({ key, x, north });
        });
        if (crew.some(({ role }) => role === 'tests')) {
            lock = put(PORTAL, 1.6);
            return null;
        }
        return alone ? null : put(HOUSE, 1);
    });
    const arch = put(ARCH, joins[joins.length - 1] ? 3.2 : 1.8);
    const track = { garage: 0, yards, plan, lock, joins, arch, lot: arch + EXIT + 1.5 + LOT.half, west: -4.6 };
    const lotEnds = track.lot + LOT.half + 1;
    const nothing = { whole: null, hall: null, desks: [], gate: null, river: null, host: null };
    if (ends === 'join') {
        const whole = put(HOUSE, 1.4);
        return { ...track, ...nothing, whole, east: Math.max(edge + 1, lotEnds) };
    }
    const hall = checked ? put(HALL, 1.9) : null;
    const first = edge + 0.6 + DESK;
    const desks = cast.readers.map(({ key }, index): Desk => {
        const row = Math.floor(index / IN_ROW);
        return { key, x: first + (index % IN_ROW) * (DESK * 2 + 0.1) + row * ASIDE, z: ROWS[row] ?? ROWS[1] };
    });
    const last = Math.max(edge, ...desks.map((desk) => desk.x));
    const stop = Math.max(edge + 4.4, middleOf(desks, edge) + 4.6, desks.length > 0 ? last + 3 : 0);
    const gate = stop + BEFORE_GATE;
    if (ends === 'gate') return { ...track, ...nothing, hall, desks, gate, east: Math.max(gate + 4, lotEnds) };
    const river: [number, number] = [gate + 3.1, gate + 8.3];
    const host = river[1] + 6.6;
    return { ...track, whole: null, hall, desks, gate, river, host, east: host + 6.6 };
}

/** How far a truck stands before the gate. */
export const BEFORE_GATE = 4.1;

const middleOf = (desks: Desk[], or: number) =>
    desks.length === 0 ? or : (Math.min(...desks.map(({ x }) => x)) + Math.max(...desks.map(({ x }) => x))) / 2;

/** Where trucks leave the road for the lot. */
export const exitOf = ({ arch }: Track) => arch + EXIT;

/** Where a truck stands at `at`. */
export function spotOf(track: Track, at: At): Spot {
    const lane = (x: number | null): Spot => ({ key: at, x: x ?? NaN, z: EAST, turn: 0, leaves: 'lane' });
    const aside = (x: number | null, z: number, leaves: Spot['leaves'] = 'backwards'): Spot => ({
        key: at,
        x: x ?? NaN,
        z,
        turn: z > 0 === (leaves === 'backwards') ? Math.PI / 2 : -Math.PI / 2,
        leaves,
    });
    if (at.startsWith('yard:')) {
        const yard = track.yards.find((one) => one.key === at.slice(5));
        return aside(yard?.x ?? null, yard?.north ? -8.3 : 8.3);
    }
    if (at.startsWith('join:')) return lane(track.joins[Number(at.slice(5))]);
    switch (at) {
        case 'inside':
            return aside(track.garage, -10.2, 'forwards');
        case 'garage':
            return aside(track.garage, -5.2, 'forwards');
        case 'plan':
            return lane(track.plan && track.plan - BEFORE);
        case 'lock':
            return lane(track.lock && track.lock - BEFORE);
        case 'arch':
            return lane(track.arch - BEFORE);
        case 'whole':
            return lane(track.whole);
        case 'hall':
            return lane(track.hall && track.hall + 0.4);
        case 'desks':
            return lane(track.desks.length > 0 ? middleOf(track.desks, 0) : null);
        case 'gate':
            return lane(track.gate && track.gate - BEFORE_GATE);
        case 'bridge':
            return lane(track.river && (track.river[0] + track.river[1]) / 2);
        case 'host':
            return aside(track.host, -5.2);
        default:
            return { ...aside(track.lot - 1.65, 9.8), by: [exitOf(track), LOT.drive] };
    }
}

/** What a person can press besides the agents. */
export type PlaceKey =
    | 'garage'
    | 'plan'
    | 'lock'
    | `join:${number}`
    | 'rules'
    | 'whole'
    | 'checks'
    | 'back'
    | 'gate'
    | 'host';

export interface Area {
    /** An agent's own key, or a place's. */
    key: string;
    /** The ground it takes, as west, north, east and south. */
    ground: [number, number, number, number];
    /** Where its name hangs. */
    label: [number, number, number];
    /** What stands there, for a press on a wall or a roof. */
    stands?: Block[];
}

const portal = (x: number): Block[] => [[x - 0.3, -3.7, x + 0.3, 3.7, 4.25]];
/** The arch where the tests are locked, with the padlock on top. */
const locked = (x: number): Block[] => [...portal(x), [x - 0.8, -0.5, x + 0.8, 0.5, 6.4]];
const together = (x: number): Block[] => [[x - 3.5, -0.5, x + 3.5, 3.2, 4]];

export function areasOf(track: Track): Area[] {
    const { garage, yards, plan, lock, joins, arch, whole, hall, lot, desks, gate, host } = track;
    const around = (
        key: string,
        x: number | null,
        half: number,
        [north, south]: [number, number],
        label: [number, number],
        stands?: (x: number) => Block[],
    ): Area[] =>
        x === null
            ? []
            : [{ key, ground: [x - half, north, x + half, south], label: [x, ...label], stands: stands?.(x) }];
    const house = (key: PlaceKey, x: number | null) => around(key, x, HOUSE, [-3.3, 4.8], [4.7, 1.7], together);
    return [
        ...around('garage', garage, GARAGE, [-13.7, -3.3], [5, -10.4], STANDS.garage),
        ...yards.flatMap(({ key, x, north }) =>
            north
                ? around(key, x, YARD, [-YARDS.far, -YARDS.near], [1.4, -YARDS.far])
                : around(key, x, YARD, [YARDS.near, YARDS.far], [0, YARDS.far + 1]),
        ),
        ...around('plan', plan, PORTAL, [-4.2, 4.6], [4.6, 0], portal),
        ...around('lock', lock, PORTAL, [-4.2, 4.6], [4.6, 0], locked),
        ...joins.flatMap((x, index) => house(`join:${index}`, x)),
        ...around('rules', arch, ARCH, [-4, 4], [5.4, 0], STANDS.rules),
        ...house('whole', whole),
        ...around('checks', hall, HALL, [-4, 4.4], [5, -4.4], STANDS.checks),
        ...around('back', lot, LOT.half, [LOT.north - 0.3, LOT.south], [0, 14.4]),
        ...desks.map(({ key, x, z }): Area => ({
            key,
            ground: [x - DESK, z - 1.3, x + DESK, z + 1.6],
            label: [x, 2.5, z],
            stands: [[x - 1.05, z - 0.8, x + 1.05, z + 0.95, 2]],
        })),
        ...(gate === null
            ? []
            : [
                  {
                      key: 'gate',
                      // With room for the truck that waits before it.
                      ground: [gate - 4.2, -4.3, gate + 2.2, 6.6],
                      label: [gate, 6.6, 0],
                      stands: STANDS.gate(gate),
                  } satisfies Area,
              ]),
        ...around('host', host, 5.5, [-13.4, -3.3], [6, -12], STANDS.host),
    ];
}

/** How the name of an agent hangs, so that it hides nobody at work. */
export function hangsOf({ yards, desks }: Track, key: string): Label['hangs'] {
    if (desks.some((desk) => desk.key === key)) return desks.length > 1 ? 'stair' : 'over';
    return yards.some((yard) => yard.key === key && yard.north) ? 'over' : 'under';
}
