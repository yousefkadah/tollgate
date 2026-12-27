/*
 * The few vectors, matrices and solid shapes the road is built from. Nothing here knows a browser.
 */

export type Vec = [number, number, number];
export type Matrix = Float32Array;

export const sub = (a: Vec, b: Vec): Vec => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
export const dot = (a: Vec, b: Vec) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
export const cross = (a: Vec, b: Vec): Vec => [
    a[1] * b[2] - a[2] * b[1],
    a[2] * b[0] - a[0] * b[2],
    a[0] * b[1] - a[1] * b[0],
];
export const norm = (a: Vec): Vec => {
    const length = Math.hypot(...a) || 1;
    return [a[0] / length, a[1] / length, a[2] / length];
};

/** A matrix, a column on each line. */
const rows = (...four: number[][]) => new Float32Array(four.flat());

/** A look into the picture: from where, and which way. */
export interface Ray {
    from: Vec;
    way: Vec;
}

/** How far along a look a box is, by its lowest and its highest corner. Infinitely far where it isn't. */
export function meets({ from, way }: Ray, low: Vec, high: Vec): number {
    let [near, far] = [0, Infinity];
    for (const i of [0, 1, 2]) {
        const [a, b] = [(low[i] - from[i]) / way[i], (high[i] - from[i]) / way[i]];
        near = Math.max(near, Math.min(a, b));
        far = Math.min(far, Math.max(a, b));
    }
    return near <= far ? near : Infinity;
}

export function multiply(a: Matrix, b: Matrix): Matrix {
    const out = new Float32Array(16);
    for (let c = 0; c < 4; c++) {
        for (let r = 0; r < 4; r++) {
            for (let k = 0; k < 4; k++) out[c * 4 + r] += a[k * 4 + r] * b[c * 4 + k];
        }
    }
    return out;
}

/** The world as seen from `eye`, looking at `target`. */
export function look(eye: Vec, target: Vec): Matrix {
    const f = norm(sub(target, eye));
    const s = norm(cross(f, [0, 1, 0]));
    const u = cross(s, f);
    return rows(
        [s[0], u[0], -f[0], 0],
        [s[1], u[1], -f[1], 0],
        [s[2], u[2], -f[2], 0],
        [-dot(s, eye), -dot(u, eye), dot(f, eye), 1],
    );
}

/** A view in which what is far looks smaller. */
export function perspective(angle: number, aspect: number, near: number, far: number): Matrix {
    const f = 1 / Math.tan(angle / 2);
    const depth = near - far;
    return rows(
        [f / aspect, 0, 0, 0],
        [0, f, 0, 0],
        [0, 0, (far + near) / depth, -1],
        [0, 0, (2 * far * near) / depth, 0],
    );
}

/** A view without depth, as the sun sees it. */
export const parallel = (w: number, h: number, near: number, far: number): Matrix =>
    rows([1 / w, 0, 0, 0], [0, 1 / h, 0, 0], [0, 0, -2 / (far - near), 0], [0, 0, -(far + near) / (far - near), 1]);

/** Moves to a point, turned by `turn` around the vertical and by `tip` around its own length. */
export function at(x: number, y: number, z: number, turn = 0, tip = 0, size = 1): Matrix {
    const [c, s, a, b] = [Math.cos(turn), Math.sin(turn), Math.cos(tip), Math.sin(tip)];
    return rows(
        [c * size, 0, s * size, 0],
        [-s * b * size, a * size, c * b * size, 0],
        [-s * a * size, -b * size, c * a * size, 0],
        [x, y, z, 1],
    );
}

export const rgb = (hex: string): Vec => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255) as Vec;

/** What a surface is made of. A window is lit at night, and a light always is. */
export const PLAIN = 0;
export const WINDOW = 1;
export const WATER = 2;
export const LIGHT = 3;

/** How many numbers one corner takes: where it is, where it faces, its color and what it is made of. */
export const CORNER = 10;

interface Round {
    sides?: number;
    along?: 'y' | 'z';
    top?: number;
    of?: number;
}

/** A solid put together from simple ones. */
export class Shape {
    readonly corners: number[] = [];

    private corner(p: Vec, n: Vec, c: Vec, of: number) {
        this.corners.push(...p, ...n, ...c, of);
    }

    tri(a: Vec, b: Vec, c: Vec, color: Vec, of = PLAIN): this {
        const n = norm(cross(sub(b, a), sub(c, a)));
        for (const p of [a, b, c]) this.corner(p, n, color, of);
        return this;
    }

    quad(a: Vec, b: Vec, c: Vec, d: Vec, color: Vec, of = PLAIN): this {
        return this.tri(a, b, c, color, of).tri(a, c, d, color, of);
    }

    /** A box that stands at `y` over the middle `x`, `z`. Its underside is never seen, so it has none. */
    box(x: number, y: number, z: number, w: number, h: number, d: number, hex: string, of = PLAIN): this {
        const c = rgb(hex);
        const [x0, x1, y1, z0, z1] = [x - w / 2, x + w / 2, y + h, z - d / 2, z + d / 2];
        return this.quad([x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0], c, of)
            .quad([x0, y, z1], [x1, y, z1], [x1, y1, z1], [x0, y1, z1], c, of)
            .quad([x1, y, z0], [x0, y, z0], [x0, y1, z0], [x1, y1, z0], c, of)
            .quad([x1, y, z1], [x1, y, z0], [x1, y1, z0], [x1, y1, z1], c, of)
            .quad([x0, y, z0], [x0, y, z1], [x0, y1, z1], [x0, y1, z0], c, of);
    }

    floor(x0: number, z0: number, x1: number, z1: number, y: number, hex: string, of = PLAIN): this {
        return this.quad([x0, y, z1], [x1, y, z1], [x1, y, z0], [x0, y, z0], rgb(hex), of);
    }

    /** A roof whose ridge runs away from the viewer, so its gable faces the road. */
    gable(x: number, y: number, z: number, w: number, h: number, d: number, hex: string, end: string): this {
        const [c, e] = [rgb(hex), rgb(end)];
        const [x0, x1, y1, z0, z1] = [x - w / 2, x + w / 2, y + h, z - d / 2, z + d / 2];
        const front = z1 - 0.12;
        return this.quad([x1, y, z1], [x1, y, z0], [x, y1, z0], [x, y1, z1], c)
            .quad([x0, y, z0], [x0, y, z1], [x, y1, z1], [x, y1, z0], c)
            .tri([x0, y, front], [x1, y, front], [x, y1, front], e)
            .tri([x1, y, z0], [x0, y, z0], [x, y1, z0], e);
    }

    tube(x: number, y: number, z: number, r: number, h: number, hex: string, how: Round = {}): this {
        const { sides = 16, along = 'y', top = r, of = PLAIN } = how;
        const c = rgb(hex);
        const upright = along === 'y';
        const put = (a: number, radius: number, t: number): Vec =>
            upright
                ? [x + Math.cos(a) * radius, y + t * h, z + Math.sin(a) * radius]
                : [x + Math.cos(a) * radius, y + Math.sin(a) * radius, z + t * h];
        const out = (a: number): Vec => (upright ? [Math.cos(a), 0, Math.sin(a)] : [Math.cos(a), Math.sin(a), 0]);
        for (let i = 0; i < sides; i++) {
            const a = (i / sides) * Math.PI * 2;
            const b = ((i + 1) / sides) * Math.PI * 2;
            const [p, q, s, t] = [put(a, r, 0), put(b, r, 0), put(b, top, 1), put(a, top, 1)];
            const [na, nb] = [out(a), out(b)];
            for (const [v, n] of [
                [p, na],
                [q, nb],
                [s, nb],
                [p, na],
                [s, nb],
                [t, na],
            ]) {
                this.corner(v, n, c, of);
            }
            for (const [level, radius, way] of [
                [1, top, 1],
                [0, r, -1],
            ]) {
                const n: Vec = upright ? [0, way, 0] : [0, 0, way];
                for (const v of [put(0, 0, level), put(a, radius, level), put(b, radius, level)]) {
                    this.corner(v, n, c, of);
                }
            }
        }
        return this;
    }

    ball(x: number, y: number, z: number, r: number, hex: string, of = PLAIN, squash = 1): this {
        const c = rgb(hex);
        const [up, round] = [10, 14];
        const out = (i: number, j: number): Vec => {
            const a = (i / up) * Math.PI;
            const b = (j / round) * Math.PI * 2;
            return [Math.sin(a) * Math.cos(b), Math.cos(a), Math.sin(a) * Math.sin(b)];
        };
        const put = (n: Vec): Vec => [x + n[0] * r, y + n[1] * r * squash, z + n[2] * r];
        for (let i = 0; i < up; i++) {
            for (let j = 0; j < round; j++) {
                const [a, b, d, e] = [out(i, j), out(i + 1, j), out(i + 1, j + 1), out(i, j + 1)];
                for (const n of [a, b, d, a, d, e]) this.corner(put(n), n, c, of);
            }
        }
        return this;
    }

    ring(x: number, y: number, z: number, inner: number, outer: number, hex: string): this {
        const c = rgb(hex);
        const put = (r: number, a: number): Vec => [x + Math.cos(a) * r, y, z + Math.sin(a) * r];
        for (let i = 0; i < 40; i++) {
            const a = (i / 40) * Math.PI * 2;
            const b = ((i + 1) / 40) * Math.PI * 2;
            this.quad(put(inner, b), put(outer, b), put(outer, a), put(inner, a), c, LIGHT);
        }
        return this;
    }

    /** A line on the ground around a rectangle. */
    frame(x0: number, z0: number, x1: number, z1: number, y: number, wide: number, hex: string): this {
        for (const z of [z0, z1 - wide]) this.floor(x0, z, x1, z + wide, y, hex, LIGHT);
        for (const x of [x0, x1 - wide]) this.floor(x, z0 + wide, x + wide, z1 - wide, y, hex, LIGHT);
        return this;
    }
}
