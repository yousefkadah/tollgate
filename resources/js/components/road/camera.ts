import { type Matrix, type Vec, look, multiply, norm, perspective, sub } from './shapes';

const ANGLE = 0.42;

export interface View {
    /** The point on the ground it looks at. */
    x: number;
    z: number;
    turn: number;
    tilt: number;
    zoom: number;
}

/** The whole road, from the garages to the code hosts. */
export const WHOLE: View = { x: 12.4, z: 0.6, turn: -0.3, tilt: 0.66, zoom: 1 };

/** Half of what the whole road takes from side to side, seen from there, and how near its front may come. */
const HALF = 37;
const NEAREST = 88;

const CLOSEST = 3.4;
const between = (value: number, least: number, most: number) => Math.min(most, Math.max(least, value));

/** Looks at the road, and moves smoothly to where it should look next. */
export class Camera {
    view: View = { ...WHOLE };
    aim: View = { ...WHOLE };
    /** How large the picture is, in the page's own pixels. */
    size = { width: 1, height: 1 };
    eye: Vec = [0, 0, 0];
    matrix: Matrix = new Float32Array(16);

    constructor() {
        this.settle();
    }

    resize(width: number, height: number) {
        this.size = { width: Math.max(1, width), height: Math.max(1, height) };
        this.settle();
    }

    /** Looks at the whole road again. */
    whole() {
        this.aim = { ...WHOLE };
    }

    goTo(x: number, z: number, zoom: number) {
        this.aim = { ...this.aim, x: between(x, -20, 45), z: between(z, -9, 10), zoom };
    }

    zoomBy(times: number) {
        this.aim.zoom = between(this.aim.zoom * times, 0.8, CLOSEST);
    }

    turnBy(angle: number) {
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
        const aspect = this.size.width / this.size.height;
        return Math.max(HALF / (Math.tan(ANGLE / 2) * aspect), NEAREST) / this.view.zoom;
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

    /** The point on the ground under a pixel, or `null` where it shows the sky. */
    onGround(px: number, py: number): [number, number] | null {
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
        const ray = ahead.map((value, i) => value + side[i] * right + up[i] * high) as Vec;
        if (ray[1] > -1e-4) return null;
        const far = -this.eye[1] / ray[1];
        return [this.eye[0] + ray[0] * far, this.eye[2] + ray[2] * far];
    }
}
