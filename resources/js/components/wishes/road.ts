/*
 * How the road from a wish to the projects is drawn: one road that forks into a lane for each
 * project. On a wide page the lanes run beside each other to the right of the fork. A narrow one
 * has no room for that, so there the road comes down the left side and the lanes turn off it.
 */

/** Where a truck can stand: on the way to the first yes, or on the lane of a project. */
export type Stop = 'wish' | 'yes' | 'waits' | 'build' | 'checks' | 'approve' | 'after' | 'project';

/** The stops with something beside the road, and where that is on a lane. */
export type Station = 'build' | 'checks' | 'approve' | 'project';

export interface Spot {
    x: number;
    y: number;
}

export interface LaneWay {
    /** The whole way from the wish to the project. */
    path: string;
    length: number;
    y: number;
    /** Where the lane starts to be straight. */
    from: number;
}

export interface Layout {
    narrow: boolean;
    width: number;
    height: number;
    /** The road before the fork, and the wish and the first gate on it. */
    trunk: { path: string; wish: Spot; yes: Spot };
    lanes: LaneWay[];
    stations: Record<Station, number>;
}

/** How long a truck is with the room behind it. */
export const TRUCK = 46;
/** What a page needs for lanes beside the fork. */
const WIDE = 620;
const BEND = 26;
/** The room a lane takes, with its stations above it and its name below. */
const LANE = 92;

/** The layout on a page `width` wide. Every lane keeps its place, whether a task is on it or not. */
export function layoutOf(width: number, count: number): Layout {
    const narrow = width < WIDE;
    const top = narrow ? 128 : 30;
    const ys = Array.from({ length: count }, (_, index) => top + (index + 1) * LANE - 34);
    const height = top + count * LANE + 6;
    const end = width - (narrow ? 34 : 56);

    if (narrow) {
        const x = 30;
        const from = x + BEND;
        const lanes = ys.map((y) => lane(`M${x} 0V${y - BEND}A${BEND} ${BEND} 0 0 0 ${from} ${y}H${end}`, y, from));
        const [first = 0] = ys;
        return {
            narrow,
            width,
            height,
            trunk: { path: `M${x} 0V${first - BEND}`, wish: { x, y: 30 }, yes: { x, y: 92 } },
            lanes,
            stations: stationsOf(from + 34, end),
        };
    }

    const trunk = ys.length > 0 ? (ys[0] + ys[ys.length - 1]) / 2 : height / 2;
    const fork = 176;
    const lanes = ys.map((y) => {
        const away = Math.abs(y - trunk);
        const bend = Math.min(BEND, away / 2);
        const from = fork + 2 * BEND;
        const down = Math.sign(y - trunk);
        // Two quarter turns with a straight piece between them, or none where the lane goes straight on.
        const turns =
            away === 0
                ? ''
                : `A${bend} ${bend} 0 0 ${down > 0 ? 1 : 0} ${fork + bend} ${trunk + down * bend}V${y - down * bend}A${bend} ${bend} 0 0 ${down > 0 ? 0 : 1} ${fork + 2 * bend} ${y}`;
        return lane(`M0 ${trunk}H${fork}${turns}H${end}`, y, from);
    });
    return {
        narrow,
        width,
        height,
        trunk: { path: `M0 ${trunk}H${fork}`, wish: { x: 48, y: trunk }, yes: { x: 146, y: trunk } },
        lanes,
        stations: stationsOf(fork + 2 * BEND + 46, end),
    };
}

const lane = (path: string, y: number, from: number): LaneWay => ({ path, length: lengthOf(path), y, from });

function stationsOf(from: number, end: number): Record<Station, number> {
    const at = (share: number) => from + (end - from) * share;
    return { build: at(0.28), checks: at(0.52), approve: at(0.77), project: end };
}

/**
 * How much of the lane `index` is behind a truck at `stop`, as a share of it, when `before` other
 * trucks stand there already.
 */
export function shareAt(layout: Layout, index: number, stop: Stop, before = 0): number {
    const lane = layout.lanes[index];
    const { build, checks, approve, project } = layout.stations;
    const { trunk, narrow } = layout;
    const behind = before * TRUCK;
    // The lanes end straight, so their length is known from the end.
    const on = (x: number) => lane.length - (project - x);
    const places: Record<Stop, number> = {
        wish: narrow ? trunk.wish.y : trunk.wish.x,
        yes: (narrow ? trunk.yes.y : trunk.yes.x) - 34,
        waits: on(lane.from + 10),
        build: on(build),
        checks: on(checks),
        approve: on(approve) - 30,
        after: on(Math.min((approve + project) / 2, project - 30)),
        // It drives up to the door, and is gone once it is there.
        project: on(project) - 8,
    };
    return Math.max(0, places[stop] - behind) / lane.length;
}

/** How long a path of level and upright lines and quarter turns is. */
function lengthOf(path: string): number {
    let [x, y, length] = [0, 0, 0];
    for (const [, kind, rest] of path.matchAll(/([MHVA])([^MHVA]*)/g)) {
        const numbers = rest
            .trim()
            .split(/[\s,]+/)
            .map(Number);
        if (kind === 'M') [x, y] = numbers;
        else if (kind === 'H') {
            length += Math.abs(numbers[0] - x);
            [x] = numbers;
        } else if (kind === 'V') {
            length += Math.abs(numbers[0] - y);
            [y] = numbers;
        } else {
            length += (Math.PI / 2) * numbers[0];
            [x, y] = numbers.slice(-2);
        }
    }
    return length;
}
