import { CORNER, type Matrix, type Shape, type Vec, at, dot, look, multiply, norm, parallel, rgb } from './shapes';

/*
 * Draws shapes and pictures with the browser's own WebGL: one sun with soft shadows, water, and
 * street lamps at night.
 */

const MOST_LAMPS = 12;
const SHADOWS = 2048;
const SUN = norm([-0.52, 0.92, 0.5]);
export const STILL = at(0, 0, 0);

/** The part of the ground a road takes: its middle, and how far it reaches from there. */
export interface Land {
    x: number;
    half: number;
}

/** The land as the sun sees it. */
function shadeOf({ x, half }: Land): Matrix {
    const [wide, high] = [Math.max(46, 0.7 * half + 12), Math.max(34, 0.57 * half + 9)];
    return multiply(parallel(wide, high, 10, 170), look([x + SUN[0] * 85, SUN[1] * 85, SUN[2] * 85], [x, 0, 0]));
}

const SOLID = `#version 300 es
layout(location=0) in vec3 p; layout(location=1) in vec3 n; layout(location=2) in vec3 c; layout(location=3) in float m;
uniform mat4 M, VP, SP; out vec3 w, N, C; flat out int kind; out vec4 S;
void main() {
    vec4 q = M * vec4(p, 1.);
    w = q.xyz; N = mat3(M) * n; C = c; kind = int(m + .5); S = SP * q;
    gl_Position = VP * q;
}`;

const SURFACE = `#version 300 es
precision highp float; precision highp sampler2DShadow;
in vec3 w, N, C; flat in int kind; in vec4 S; out vec4 o;
uniform sampler2DShadow shade; uniform vec3 sun, back, land; uniform float night, time; uniform int lamps; uniform vec3 lamp[${MOST_LAMPS}];
vec3 lin(vec3 c) { return pow(c, vec3(2.2)); }
float lit(vec3 n) {
    vec3 q = S.xyz / S.w * .5 + .5;
    if (q.x < 0. || q.x > 1. || q.y < 0. || q.y > 1.) return 1.;
    float bias = .0007 + .0016 * (1. - max(dot(n, sun), 0.)), sum = 0.;
    for (int i = -2; i <= 2; i++) for (int j = -2; j <= 2; j++)
        sum += texture(shade, vec3(q.xy + vec2(i, j) / ${SHADOWS}. * 1.15, q.z - bias));
    return sum / 25.;
}
void main() {
    vec3 n = normalize(N), base = lin(C);
    if (kind == 2) {
        float a = sin(w.z * 2.3 + time * .8 + sin(w.x * .9 + w.z * .31) * 1.6) * sin(w.x * 1.4 - w.z * .23 + time * .35);
        base *= 1. + .07 * a;
        base += smoothstep(.80, .93, a) * .10;
    }
    float d = max(dot(n, sun), 0.) * lit(n), up = n.y * .5 + .5;
    vec3 day = base * (mix(vec3(.30, .36, .50), vec3(.62, .68, .80), up) + vec3(1., .95, .86) * .62 * d);
    vec3 dark = base * (mix(vec3(.012, .016, .045), vec3(.018, .026, .074), up) + vec3(.022, .032, .085) * d);
    vec3 glow = vec3(0.);
    if (night > .01) for (int i = 0; i < lamps; i++) {
        vec3 l = lamp[i] - w;
        float r = dot(l, l);
        glow += max(dot(n, l / sqrt(r)), .10) / (1. + .10 * r + .012 * r * r);
    }
    dark += base * vec3(1., .78, .42) * glow * 1.35;
    if (kind == 1) dark = mix(dark, lin(vec3(1., .84, .50)), .82);
    if (kind == 3) { day = base * 1.02; dark = base * 1.12; }
    vec3 c = mix(day, dark, night);
    c = mix(c, back, smoothstep(land.y, land.z, distance(w.xz, vec2(land.x, 0.))));
    o = vec4(pow(c, vec3(1. / 2.2)), 1.);
}`;

const DEPTH = `#version 300 es
precision mediump float; void main() {}`;

const FLAT = `#version 300 es
layout(location=0) in vec3 p; layout(location=1) in vec2 u; uniform mat4 M, VP; out vec2 U;
void main() { U = u; gl_Position = VP * (M * vec4(p, 1.)); }`;

const PICTURE = `#version 300 es
precision highp float; in vec2 U; uniform sampler2D image; uniform float dim; out vec4 o;
void main() { vec4 t = texture(image, U); o = vec4(t.rgb * dim, t.a); }`;

export interface Model {
    array: WebGLVertexArrayObject;
    buffer: WebGLBuffer;
    corners: number;
}

/** A picture on a flat piece, such as a logo on a wall. */
export interface Decal {
    image: WebGLTexture;
    model: Model;
}

/** A model where it stands. One without a shadow lies on the ground or is made of light. */
export interface Thing {
    model: Model;
    where: Matrix;
    flat?: boolean;
}

export interface Picture {
    view: Matrix;
    /** From 0, day, to 1. */
    night: number;
    time: number;
    land: Land;
    ground: string;
    lamps: [number, number][];
    things: Thing[];
    decals: { decal: Decal; where: Matrix }[];
}

class Program {
    private readonly known = new Map<string, WebGLUniformLocation | null>();
    private readonly program: WebGLProgram;

    constructor(
        private readonly gl: WebGL2RenderingContext,
        vertex: string,
        fragment: string,
    ) {
        this.program = gl.createProgram();
        for (const [type, code] of [
            [gl.VERTEX_SHADER, vertex],
            [gl.FRAGMENT_SHADER, fragment],
        ] as const) {
            const shader = gl.createShader(type)!;
            gl.shaderSource(shader, code);
            gl.compileShader(shader);
            gl.attachShader(this.program, shader);
        }
        gl.linkProgram(this.program);
        if (!gl.getProgramParameter(this.program, gl.LINK_STATUS)) {
            throw new Error(gl.getProgramInfoLog(this.program) ?? 'The road can’t be drawn here.');
        }
    }

    use() {
        this.gl.useProgram(this.program);
    }

    at(name: string): WebGLUniformLocation | null {
        let place = this.known.get(name);
        if (place === undefined) {
            place = this.gl.getUniformLocation(this.program, name);
            this.known.set(name, place);
        }
        return place;
    }
}

/** Four corners of a picture: top left, top right, bottom right, bottom left. */
export type Corners = [Vec, Vec, Vec, Vec];

export class Painter {
    private readonly solid: Program;
    private readonly depth: Program;
    private readonly flat: Program;
    private readonly shadow: { map: WebGLTexture; frame: WebGLFramebuffer };

    private constructor(private readonly gl: WebGL2RenderingContext) {
        this.solid = new Program(gl, SOLID, SURFACE);
        this.depth = new Program(gl, SOLID, DEPTH);
        this.flat = new Program(gl, FLAT, PICTURE);
        this.shadow = { map: gl.createTexture(), frame: gl.createFramebuffer() };
        gl.bindTexture(gl.TEXTURE_2D, this.shadow.map);
        const size = [SHADOWS, SHADOWS, 0] as const;
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.DEPTH_COMPONENT24, ...size, gl.DEPTH_COMPONENT, gl.UNSIGNED_INT, null);
        for (const [key, value] of [
            [gl.TEXTURE_MIN_FILTER, gl.LINEAR],
            [gl.TEXTURE_MAG_FILTER, gl.LINEAR],
            [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE],
            [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE],
            [gl.TEXTURE_COMPARE_MODE, gl.COMPARE_REF_TO_TEXTURE],
            [gl.TEXTURE_COMPARE_FUNC, gl.LEQUAL],
        ]) {
            gl.texParameteri(gl.TEXTURE_2D, key, value);
        }
        gl.bindFramebuffer(gl.FRAMEBUFFER, this.shadow.frame);
        gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.TEXTURE_2D, this.shadow.map, 0);
        gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    }

    /** `null` where the browser can't draw this way. */
    static on(canvas: HTMLCanvasElement): Painter | null {
        const gl = canvas.getContext('webgl2', { antialias: true, alpha: false, powerPreference: 'low-power' });
        if (!gl) return null;
        try {
            return new Painter(gl);
        } catch {
            return null;
        }
    }

    /** Gives the graphics memory back. Nothing can be drawn afterwards. */
    close() {
        this.gl.getExtension('WEBGL_lose_context')?.loseContext();
    }

    model(shape: Shape): Model {
        const { gl } = this;
        const sizes = [3, 3, 3, 1];
        return this.load(new Float32Array(shape.corners), CORNER, sizes, gl.STATIC_DRAW);
    }

    private load(numbers: Float32Array, each: number, sizes: number[], use: number): Model {
        const { gl } = this;
        const array = gl.createVertexArray();
        const buffer = gl.createBuffer();
        gl.bindVertexArray(array);
        gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
        gl.bufferData(gl.ARRAY_BUFFER, numbers, use);
        let from = 0;
        sizes.forEach((size, index) => {
            gl.enableVertexAttribArray(index);
            gl.vertexAttribPointer(index, size, gl.FLOAT, false, each * 4, from * 4);
            from += size;
        });
        return { array, buffer, corners: numbers.length / each };
    }

    forget({ array, buffer }: Model) {
        this.gl.deleteVertexArray(array);
        this.gl.deleteBuffer(buffer);
    }

    /** Takes a picture down, with the piece it is on. Two of them may share the picture. */
    takeDown({ image, model }: Decal) {
        this.gl.deleteTexture(image);
        this.forget(model);
    }

    /** A picture drawn on a canvas of its own. */
    image(width: number, height: number, draw: (paper: CanvasRenderingContext2D) => void): WebGLTexture {
        const { gl } = this;
        const canvas = document.createElement('canvas');
        canvas.width = width;
        canvas.height = height;
        const paper = canvas.getContext('2d');
        if (paper) draw(paper);
        const texture = gl.createTexture();
        gl.bindTexture(gl.TEXTURE_2D, texture);
        gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, canvas);
        gl.generateMipmap(gl.TEXTURE_2D);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
        const sharp = gl.getExtension('EXT_texture_filter_anisotropic');
        if (sharp) gl.texParameterf(gl.TEXTURE_2D, sharp.TEXTURE_MAX_ANISOTROPY_EXT, 8);
        return texture;
    }

    decal(image: WebGLTexture, corners: Corners): Decal {
        const on = [
            [0, 0],
            [1, 0],
            [1, 1],
            [0, 1],
        ];
        const numbers = [0, 1, 2, 0, 2, 3].flatMap((i) => [...corners[i], ...on[i]]);
        return { image, model: this.load(new Float32Array(numbers), 5, [3, 2], this.gl.STATIC_DRAW) };
    }

    private put(program: Program, model: Model, where: Matrix) {
        const { gl } = this;
        gl.uniformMatrix4fv(program.at('M'), false, where);
        gl.bindVertexArray(model.array);
        gl.drawArrays(gl.TRIANGLES, 0, model.corners);
    }

    draw({ view, night, time, land, ground, lamps, things, decals }: Picture) {
        const { gl, solid, depth, flat, shadow } = this;
        const shade = shadeOf(land);
        gl.enable(gl.DEPTH_TEST);
        gl.disable(gl.BLEND);
        gl.depthMask(true);
        gl.bindFramebuffer(gl.FRAMEBUFFER, shadow.frame);
        gl.viewport(0, 0, SHADOWS, SHADOWS);
        gl.clear(gl.DEPTH_BUFFER_BIT);
        depth.use();
        gl.uniformMatrix4fv(depth.at('VP'), false, shade);
        for (const thing of things) if (!thing.flat) this.put(depth, thing.model, thing.where);

        gl.bindFramebuffer(gl.FRAMEBUFFER, null);
        gl.viewport(0, 0, gl.drawingBufferWidth, gl.drawingBufferHeight);
        const back = far(ground, night);
        const seen = back.map((value) => Math.min(1, Math.pow(value, 1 / 2.2)));
        gl.clearColor(seen[0], seen[1], seen[2], 1);
        gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
        solid.use();
        gl.uniformMatrix4fv(solid.at('VP'), false, view);
        gl.uniformMatrix4fv(solid.at('SP'), false, shade);
        gl.uniform3fv(solid.at('sun'), SUN);
        gl.uniform3fv(solid.at('back'), back);
        // Past the road everything fades into the ground's own color.
        gl.uniform3f(solid.at('land'), land.x, land.half + 11, land.half + 55);
        gl.uniform1f(solid.at('night'), night);
        gl.uniform1f(solid.at('time'), time);
        const lit = lamps.slice(0, MOST_LAMPS);
        gl.uniform1i(solid.at('lamps'), lit.length);
        if (lit.length > 0) {
            const bulbs = lit.flatMap(([x, z]) => [x, 4.3, z + (z < 0 ? 0.8 : -0.8)]);
            gl.uniform3fv(solid.at('lamp'), bulbs);
        }
        gl.activeTexture(gl.TEXTURE0);
        gl.bindTexture(gl.TEXTURE_2D, shadow.map);
        gl.uniform1i(solid.at('shade'), 0);
        for (const { model, where } of things) this.put(solid, model, where);

        gl.enable(gl.BLEND);
        gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
        gl.depthMask(false);
        flat.use();
        gl.uniformMatrix4fv(flat.at('VP'), false, view);
        gl.uniform1f(flat.at('dim'), 1 - night * 0.35);
        gl.uniform1i(flat.at('image'), 0);
        for (const { decal, where } of decals) {
            gl.bindTexture(gl.TEXTURE_2D, decal.image);
            this.put(flat, decal.model, where);
        }
        gl.depthMask(true);
    }
}

/** The color far away: the ground's own, lit as the shader lights it, so no edge shows. */
function far(ground: string, night: number): Vec {
    const high = dot([0, 1, 0], SUN);
    const day = [0.62 + 0.62 * high, 0.68 + 0.589 * high, 0.8 + 0.533 * high];
    const dark = [0.018 + 0.022 * high, 0.026 + 0.032 * high, 0.074 + 0.085 * high];
    return rgb(ground).map((v, i) => Math.pow(v, 2.2) * (day[i] * (1 - night) + dark[i] * night)) as Vec;
}
