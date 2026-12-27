import { EAST, type Spot, WEST } from './places';

export type Point = [number, number];

/** One stretch of a way, driven forwards or backwards. */
export interface Leg {
    points: Point[];
    backwards: boolean;
}

/** How fast a truck drives, forwards and backwards, a second, and how fast it gets there or stops. */
const FORWARDS = 10;
const BACKWARDS = 5;
const PUSH = 9;
/** How long the next truck waits when several set off at once. */
const APART = 0.7;

/** Rounds the corners of a way and lays points along them. */
export function rounded(points: Point[], radius = 2.4): Point[] {
    const way: Point[] = [points[0]];
    for (let i = 1; i < points.length - 1; i++) {
        const [a, b, c] = [points[i - 1], points[i], points[i + 1]];
        const cut = (p: Point): Point => {
            const length = Math.hypot(p[0] - b[0], p[1] - b[1]) || 1;
            const reach = Math.min(radius, length / 2);
            return [b[0] + ((p[0] - b[0]) / length) * reach, b[1] + ((p[1] - b[1]) / length) * reach];
        };
        const [p, q] = [cut(a), cut(c)];
        for (let k = 0; k <= 10; k++) {
            const t = k / 10;
            const u = 1 - t;
            way.push([u * u * p[0] + 2 * u * t * b[0] + t * t * q[0], u * u * p[1] + 2 * u * t * b[1] + t * t * q[1]]);
        }
    }
    way.push(points[points.length - 1]);
    return way;
}

/**
 * The way from one spot to another. `standing` are the trucks that stand in the lane towards the
 * code host: a truck that has to get past one takes the other lane. `null` where no truck would
 * drive, such as back up the lane; then it is simply there.
 */
export function wayBetween(from: Spot, to: Spot, standing: number[]): Leg[] | null {
    if (from.key === to.key) return [];
    const off = to.by?.[0] ?? to.x;
    const east = off >= from.x;
    const inLane = to.leaves === 'lane';
    if (inLane && !east) return null;
    const legs: Leg[] = [];
    let start: Point = [from.x, from.z];
    // Out of a garage and no further than its door needs no turn on the road.
    if (from.leaves === 'forwards' && to.leaves === 'forwards' && from.x === to.x) {
        return [{ points: [start, [to.x, to.z]], backwards: false }];
    }
    const blocked = standing.some((x) => x > from.x + 1 && x < off - 1);
    const lane = !east || blocked ? WEST : EAST;
    if (from.leaves === 'backwards') {
        const back: Point = [from.x + (east ? -3.4 : 3.4), lane];
        legs.push({ points: rounded([start, [from.x, lane], back]), backwards: true });
        start = back;
    }
    const points: Point[] = [start];
    if (from.leaves === 'forwards') points.push([from.x, lane]);
    if (from.leaves === 'lane' && lane !== EAST) points.push([from.x + 1.2, EAST], [from.x + (east ? 4 : 1.2), lane]);
    if (inLane) {
        if (lane !== EAST) points.push([to.x - 4, lane], [to.x - 1.2, EAST]);
        points.push([to.x, EAST]);
    } else {
        points.push([off, lane]);
        if (to.by) points.push([off, to.by[1]], [to.x, to.by[1]]);
        points.push([to.x, to.z]);
    }
    legs.push({
        points: rounded(points.filter((p, i) => i === 0 || apart(p, points[i - 1]) > 0.01)),
        backwards: false,
    });
    return legs;
}

const apart = (a: Point, b: Point) => Math.hypot(a[0] - b[0], a[1] - b[1]);

export interface Truck {
    id: number;
    x: number;
    z: number;
    turn: number;
    /** What is left of its way. */
    legs: Leg[];
    speed: number;
    /** How many seconds it still waits for the ones before it. */
    waits: number;
}

/** Every truck on the road, on its way to the spot its run has now. */
export class Fleet {
    readonly trucks = new Map<number, Truck>();
    private spots: ReadonlyMap<number, Spot> = new Map();

    /**
     * Sends each truck to its run's spot in `spots`. A run that is new starts where `from` says,
     * or else is simply there. `still` puts all of them there at once.
     */
    send(spots: ReadonlyMap<number, Spot>, from: (id: number) => Spot | null, still = false): void {
        for (const id of this.trucks.keys()) if (!spots.has(id)) this.trucks.delete(id);
        const standing = [...spots.values()].filter((spot) => spot.leaves === 'lane').map((spot) => spot.x);
        let ahead = [...this.trucks.values()].filter((truck) => truck.legs.length > 0).length;
        for (const [id, spot] of spots) {
            const known = this.spots.get(id);
            if (known?.key === spot.key && this.trucks.has(id)) continue;
            const start = this.trucks.has(id) ? known : from(id);
            const legs = still || !start ? null : wayBetween(start, spot, standing);
            const truck = this.trucks.get(id);
            const there = { x: spot.x, z: spot.z, turn: spot.turn };
            if (!legs || !start) {
                this.trucks.set(id, { id, ...there, legs: [], speed: 0, waits: 0 });
            } else if (truck && truck.legs.length > 0) {
                // One that is still on its way gets there first, and then goes on.
                truck.legs.push(...legs);
            } else {
                const { x, z, turn } = start;
                this.trucks.set(id, { id, x, z, turn, legs, speed: 0, waits: ahead++ * APART });
            }
        }
        this.spots = new Map(spots);
    }

    /** Drives everyone on for `seconds`. Returns whether anyone is still on the way. */
    drive(seconds: number): boolean {
        let moving = false;
        for (const truck of this.trucks.values()) {
            if (truck.legs.length === 0) continue;
            moving = true;
            if (truck.waits > 0) {
                truck.waits -= seconds;
                continue;
            }
            const [leg] = truck.legs;
            const stops = Math.sqrt(2 * PUSH * remaining(truck, leg)) + 0.5;
            truck.speed = Math.min(truck.speed + PUSH * seconds, leg.backwards ? BACKWARDS : FORWARDS, stops);
            let left = seconds * truck.speed;
            while (left > 0 && truck.legs[0] === leg) left = advance(truck, left);
            if (truck.legs[0] !== leg) truck.speed = 0;
            const spot = this.spots.get(truck.id);
            if (truck.legs.length === 0 && spot) Object.assign(truck, { x: spot.x, z: spot.z, turn: spot.turn });
        }
        return moving;
    }
}

/** How far a truck still has to go on `leg`. */
function remaining(truck: Truck, leg: Leg): number {
    let [far, here]: [number, Point] = [0, [truck.x, truck.z]];
    for (const next of leg.points.slice(1)) {
        far += apart(here, next);
        here = next;
    }
    return far;
}

/** Moves a truck along its first leg. Returns how much of `far` is left when that leg ends. */
function advance(truck: Truck, far: number): number {
    const [leg] = truck.legs;
    const next = leg.points[1];
    if (!next) {
        truck.legs.shift();
        return far;
    }
    const length = Math.hypot(next[0] - truck.x, next[1] - truck.z);
    if (length > 1e-6) {
        const way = Math.atan2(next[1] - truck.z, next[0] - truck.x) + (leg.backwards ? Math.PI : 0);
        const off = Math.atan2(Math.sin(way - truck.turn), Math.cos(way - truck.turn));
        const step = Math.min(far, length);
        truck.turn += off * Math.min(1, step * 0.9);
        truck.x += ((next[0] - truck.x) / length) * step;
        truck.z += ((next[1] - truck.z) / length) * step;
        if (step < length) return 0;
        far -= step;
    }
    leg.points.shift();
    return far;
}
