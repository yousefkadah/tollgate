import { type Matrix, type Ray, type Vec, cross, dot, look, multiply, norm, perspective, sub } from './shapes';

const ANGLE = 0.42;

export interface View {
    /** The point on the ground it looks at. */
    x: number;
    z: number;
    turn: number;
    tilt: number;
    zoom: number;
}

/** All of a road: where to look, and from how far. */
export interface Whole {
    x: number;
    z: number;
    turn: number;
    tilt: number;
    far: number;
}

/** How much there is to see of a road, and how close one can look. */
export interface Reach {
    /** The whole road in a picture of this size, in the page's own pixels. */
    whole: (width: number, height: number) => Whole;
    closest: number;
    /** How far west and east one can look. */
    west: number;
    east: number;
}

/** The dashboard's road, from the garages to the code hosts. */
export const EVERYTHING: Reach = {
    whole: (width, height) => {
        // From any nearer its ends or its front would leave the picture.
        const far = Math.max((37 * height) / (Math.tan(ANGLE / 2) * width), 88);
        return { x: 12.4, z: 0.6, turn: -0.3, tilt: 0.66, far };
    },
    closest: 3.4,
    west: -20,
    east: 45,
};

/** Something to have in the picture, and how many pixels have to stay free over and under it. */
export interface Point {
    at: Vec;
    up?: number;
    down?: number;
}

/** The nearest view that has all of `points` in a picture of this size, with a little room around them. */
export function fit(points: Point[], turn: number, tilt: number, width: number, height: number): Whole {
    const back: Vec = [Math.sin(turn) * Math.cos(tilt), Math.sin(tilt), Math.cos(turn) * Math.cos(tilt)];
    const right: Vec = [Math.cos(turn), 0, -Math.sin(turn)];
    const up = cross(back, right);
    const high = Math.tan(ANGLE / 2) * 0.96;
    // A low picture can't have all the room that is asked for.
    const free = (room = 0) => high * Math.max(0.1, 1 - (2 * room) / height);
    const wide = (high * width) / height;
    // A point is in the picture while it is at most `reach` times as far to a side as it is away.
    // So for each side of the picture there is a line for every point: how far to that side the eye
    // has to be, for how far back it is.
    const sides = (side: Vec, one: (point: Point) => number, other: (point: Point) => number) => {
        const lines = (way: 1 | -1, reach: (point: Point) => number) =>
            points.map((point) => ({
                from: way * dot(point.at, side) + reach(point) * dot(point.at, back),
                reach: reach(point),
            }));
        const [first, last] = [lines(1, one), lines(-1, other)];
        const least = first.flatMap((a) => last.map((b) => (a.from + b.from) / (a.reach + b.reach)));
        const most = (all: typeof first, away: number) =>
            Math.max(...all.map(({ from, reach }) => from - reach * away));
        return {
            least: Math.max(...least),
            // What is left over is the same on both sides.
            middle: (away: number) => (most(first, away) - most(last, away)) / 2,
        };
    };
    const across = sides(
        right,
        () => wide,
        () => wide,
    );
    const along = sides(
        up,
        (point) => free(point.up),
        (point) => free(point.down),
    );
    const far = Math.max(across.least, along.least);
    // The point on the ground that is in the middle of the picture.
    const [a, b] = [across.middle(far), along.middle(far)];
    const turned = right[0] * up[2] - right[2] * up[0];
    const x = (a * up[2] - b * right[2]) / turned;
    const z = (b * right[0] - a * up[0]) / turned;
    return { x, z, turn, tilt, far: far - dot([x, 0, z], back) };
}

const between = (value: number, least: number, most: number) => Math.min(most, Math.max(least, value));

/** Looks at a road, and moves smoothly to where it should look next. */
export class Camera {
    view!: View;
    aim!: View;
    /** How large the picture is, in the page's own pixels. */
    size = { width: 1, height: 1 };
    eye: Vec = [0, 0, 0];
    matrix: Matrix = new Float32Array(16);
    private far = 1;
    /** Whether nobody looked at anything else than all of it. */
    private all = true;

    constructor(private reach: Reach = EVERYTHING) {
        this.over(reach);
    }

    /** Looks at another road, all of it at first. */
    over(reach: Reach) {
        this.reach = reach;
        this.whole();
        this.view = { ...this.aim };
        this.settle();
    }

    resize(width: number, height: number) {
        this.size = { width: Math.max(1, width), height: Math.max(1, height) };
        this.far = this.seen().far;
        if (this.all) this.view = { ...this.whole() };
        this.settle();
    }

    private seen(): Whole {
        return this.reach.whole(this.size.width, this.size.height);
    }

    /** Looks at the whole road again. */
    whole(): View {
        const { far, ...at } = this.seen();
        this.far = far;
        this.all = true;
        this.aim = { ...at, zoom: 1 };
        return this.aim;
    }

    /** Goes to a point. It is then in the middle of the picture, or of what is left `below` the top of it. */
    goTo(x: number, z: number, zoom: number, below = 0) {
        const { west, east } = this.reach;
        const { turn, tilt } = this.aim;
        const away = ((below / this.size.height) * (this.far / zoom) * Math.tan(ANGLE / 2)) / Math.sin(tilt);
        this.all = false;
        this.aim = {
            ...this.aim,
            x: between(x - away * Math.sin(turn), west, east),
            z: between(z - away * Math.cos(turn), -9, 10),
            zoom,
        };
    }

    zoomBy(times: number) {
        this.all = false;
        this.aim.zoom = between(this.aim.zoom * times, 0.8, this.reach.closest);
    }

    /** The zoom at which about `units` of the road fit from side to side. */
    zoomFor(units: number): number {
        const across = 2 * this.far * Math.tan(ANGLE / 2) * (this.size.width / this.size.height);
        return between(across / units, 1, this.reach.closest);
    }

    turnBy(angle: number) {
        this.all = false;
        this.aim.turn = between(this.aim.turn + angle, -1.3, 1.3);
    }

    /** Moves the ground along with a pointer that went this many pixels. */
    drag(right: number, down: number) {
        const { turn, tilt } = this.view;
        const perPixel = (2 * this.distance() * Math.tan(ANGLE / 2)) / this.size.height;
        const [across, along] = [-right * perPixel, (-down * perPixel) / Math.sin(tilt)];
        this.goTo(
            this.aim.x + across * Math.cos(turn) + along * Math.sin(turn),
            this.aim.z - across * Math.sin(turn) + along * Math.cos(turn),
            this.aim.zoom,
        );
    }

    /** Goes on to where it should look. Returns whether it is still moving. */
    move(seconds: number, still = false): boolean {
        let moving = false;
        for (const key of ['x', 'z', 'turn', 'tilt', 'zoom'] as const) {
            const left = this.aim[key] - this.view[key];
            if (still || Math.abs(left) < 0.002) {
                this.view[key] = this.aim[key];
            } else {
                this.view[key] += left * (1 - Math.exp(-3.2 * seconds));
                moving = true;
            }
        }
        this.settle();
        return moving;
    }

    private distance(): number {
        return this.far / this.view.zoom;
    }

    private settle() {
        const { x, z, turn, tilt } = this.view;
        const far = this.distance();
        const flat = Math.cos(tilt) * far;
        this.eye = [x + Math.sin(turn) * flat, Math.sin(tilt) * far, z + Math.cos(turn) * flat];
        const lens = perspective(ANGLE, this.size.width / this.size.height, 6, far + 220);
        this.matrix = multiply(lens, look(this.eye, [x, 0, z]));
    }

    /** Where a point is in the picture, in pixels from its top left. */
    onScreen(x: number, y: number, z: number): [number, number] {
        const m = this.matrix;
        const w = m[3] * x + m[7] * y + m[11] * z + m[15];
        return [
            (((m[0] * x + m[4] * y + m[8] * z + m[12]) / w) * 0.5 + 0.5) * this.size.width,
            (0.5 - ((m[1] * x + m[5] * y + m[9] * z + m[13]) / w) * 0.5) * this.size.height,
        ];
    }

    /** The look through a pixel. */
    ray(px: number, py: number): Ray {
        const { x, z } = this.view;
        const ahead = norm(sub([x, 0, z], this.eye));
        const side = norm([-ahead[2], 0, ahead[0]]);
        const up: Vec = [
            side[1] * ahead[2] - side[2] * ahead[1],
            side[2] * ahead[0] - side[0] * ahead[2],
            side[0] * ahead[1] - side[1] * ahead[0],
        ];
        const reach = Math.tan(ANGLE / 2);
        const right = ((px / this.size.width) * 2 - 1) * reach * (this.size.width / this.size.height);
        const high = (1 - (py / this.size.height) * 2) * reach;
        return { from: this.eye, way: ahead.map((value, i) => value + side[i] * right + up[i] * high) as Vec };
    }
}
