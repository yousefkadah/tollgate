import type { Camera } from './camera';
import {
    GROUND,
    arm,
    block,
    building,
    hostWalls,
    outline,
    person,
    pickedRing,
    robot,
    truck,
    waitsRing,
} from './models';
import { type Decal, type Land, type Model, Painter, type Picture, type Thing } from './painter';
import { EDGE } from './places';
import { type Vec, at } from './shapes';
import { Fleet } from './traffic';

/** What a road is drawn on, and how. */
export interface Paper {
    canvas: HTMLCanvasElement;
    painter: Painter;
    /** A service's logo as an SVG document. */
    logo: (service: string) => string | null;
    /** Whether this person asked for less motion. */
    calm: boolean;
    /** Called after every picture, for what hangs over it. */
    drawn: () => void;
}

/** `null` where the browser can't draw a road. */
export function paperOn(canvas: HTMLCanvasElement, rest: Omit<Paper, 'canvas' | 'painter'>): Paper | null {
    const painter = Painter.on(canvas);
    return painter && { canvas, painter, ...rest };
}

/** What stands on a road now. */
export type Shown = Pick<Picture, 'lamps' | 'things' | 'decals'> & { land: Land };

export interface Outline {
    hover: Model;
    picked: Model;
}

/** How often a road on which nothing drives is drawn again, so its people and water still move. */
const QUIET_MS = 60;

/** Moves a value on to where it should be, fast at first. */
export const toward = (value: number, goal: number, rate: number, seconds: number) =>
    Math.abs(goal - value) < 0.004 ? goal : value + (goal - value) * (1 - Math.exp(-rate * seconds));

/**
 * A road in a picture of its own: it keeps the trucks, the light and the view moving, and draws
 * only while there is something to see. What stands on it is up to whoever extends it.
 */
export abstract class Scene {
    readonly fleet = new Fleet();
    dark = false;

    protected readonly painter: Painter;
    protected readonly calm: boolean;
    protected readonly models;
    protected time = 0;
    protected closed = false;
    private readonly blocks: Model[];
    private readonly trucks = new Map<string, Model>();
    protected readonly badges = new Map<string, Decal[]>();
    private readonly loading = new Set<string>();
    private night = 0;
    private last = 0;
    private asked = 0;
    private seen = true;

    protected constructor(
        private readonly paper: Paper,
        readonly camera: Camera,
    ) {
        const { painter, calm } = paper;
        this.painter = painter;
        this.calm = calm;
        this.models = {
            robot: painter.model(robot()),
            person: painter.model(person()),
            arm: painter.model(arm()),
            waits: painter.model(waitsRing()),
            picked: painter.model(pickedRing()),
        };
        this.blocks = ['#1b2cc1', '#5fd0c5', '#7692ff', '#abd2fa'].map((color) => painter.model(block(color)));
    }

    /** Moves what is its own on. Returns whether something moves that has to look smooth. */
    protected abstract move(seconds: number): boolean;
    /** What there is to draw, or `null` while there is nothing. */
    protected abstract shown(): Shown | null;

    close() {
        this.closed = true;
        cancelAnimationFrame(this.asked);
        this.painter.close();
    }

    resize(width: number, height: number) {
        const { canvas } = this.paper;
        const sharp = Math.min(window.devicePixelRatio || 1, 2);
        canvas.width = Math.round(width * sharp);
        canvas.height = Math.round(height * sharp);
        this.camera.resize(width, height);
        // Setting its size empties the picture, so it is drawn at once.
        this.frame();
        this.wake();
    }

    /** Whether anyone can see the picture now. */
    show(seen: boolean) {
        this.seen = seen;
        this.wake();
    }

    /** Looks somewhere else because a person said so. */
    look(how: (camera: Camera) => void) {
        how(this.camera);
        this.wake();
    }

    wake() {
        if (this.closed || !this.seen || this.asked) return;
        this.asked = requestAnimationFrame((now) => this.tick(now));
    }

    private tick(now: number) {
        this.asked = 0;
        if (this.closed || !this.seen) return;
        const seconds = Math.min(0.1, Math.max(0, (now - this.last) / 1000));
        this.last = now;
        this.time += seconds;
        const night = this.night;
        this.night = this.calm ? (this.dark ? 1 : 0) : toward(this.night, this.dark ? 1 : 0, 2.6, seconds);
        const busy = this.move(seconds);
        const looking = this.camera.move(seconds, this.calm);
        if (!this.frame()) return;
        if (busy || looking || night !== this.night) {
            this.wake();
        } else if (!this.calm) {
            // People and water move slowly enough for fewer pictures.
            this.asked = window.setTimeout(() => {
                this.asked = 0;
                this.wake();
            }, QUIET_MS);
        }
    }

    private frame(): boolean {
        const shown = this.shown();
        if (!shown) return false;
        this.painter.draw({
            view: this.camera.matrix,
            night: this.night,
            time: this.calm ? 0 : this.time,
            ground: GROUND,
            ...shown,
        });
        this.paper.drawn();
        return true;
    }

    /** A slow up and down, or nothing for whoever asked for less motion. */
    protected wave(speed: number, by = 0): number {
        return this.calm ? 0 : Math.sin(this.time * speed + by);
    }

    protected truck(color: string): Model {
        const known = this.trucks.get(color) ?? this.painter.model(truck(color));
        this.trucks.set(color, known);
        return known;
    }

    /** A robot at `x` that carries blocks to what it builds, on this side of the road or, for -1, beyond it. */
    protected building(id: number, x: number, side: 1 | -1 = 1): Thing[] {
        const bob = this.calm ? 0 : 1;
        const by = Math.sin(this.time * 0.55 + id) * 0.5 + 0.5;
        const hop = Math.abs(Math.sin(this.time * 5 + id)) * 0.07 * bob;
        const done = this.calm ? 5 : Math.floor((this.time * 0.5 + id * 1.7) % 7);
        return [
            {
                model: this.models.robot,
                where: at(x + 1.4 + by * 0.4 * bob, hop, (11.4 - by * 3.2 * bob) * side, 0.5 + by),
            },
            ...Array.from({ length: done }, (_, k) => ({
                model: this.blocks[(k + id) % this.blocks.length],
                where: at(x - 1.9 + (k % 3) * 0.8, 0.05 + Math.floor(k / 3) * 0.5, 12.1 * side),
            })),
        ];
    }

    /** The two robots that run the checks in the hall at `x`. */
    protected checkers(x: number, busy: boolean): Thing[] {
        return [
            [x - 2.4, 0.5],
            [x + 2.3, -0.5],
        ].map(([by, turn]) => ({
            model: this.models.robot,
            where: at(by, busy ? Math.abs(this.wave(4, by)) * 0.08 : 0, EDGE + 1.7, turn + Math.PI),
        }));
    }

    /** Whoever a truck waits for, beside the road. */
    protected waiting(x: number, z: number, waits: boolean): Thing[] {
        const person = { model: this.models.person, where: at(x, waits ? Math.abs(this.wave(2.6)) * 0.1 : 0, z, -0.6) };
        if (!waits) return [person];
        const size = 0.36 + 0.05 * this.wave(2.6);
        return [person, { model: this.models.waits, where: at(x, 0, z, 0, 0, size), flat: true }];
    }

    /** The barriers of a gate at `x`, the near one up by `lift`. */
    protected barriers(x: number, lift: number): Thing[] {
        return [
            { model: this.models.arm, where: at(x - 1.7, 1.02, EDGE + 0.1, 0, lift * 1.32) },
            { model: this.models.arm, where: at(x - 1.7, 1.02, -EDGE - 0.1, Math.PI) },
        ];
    }

    /**
     * The lines around places: one for where the pointer is, and one for what is picked. Around one
     * with walls the line is `high` enough to lie on them.
     */
    protected outlinesOf<K>(
        areas: { key: K; ground: [number, number, number, number]; high?: number }[],
    ): Map<K, Outline> {
        return new Map(
            areas.map(({ key, ground, high }) => {
                const line = (picked: boolean) => this.painter.model(outline(ground, picked, high));
                return [key, { hover: line(false), picked: line(true) }];
            }),
        );
    }

    /** Gives back what a road that isn't there any more was drawn with. */
    protected clear({ land, outlines, signs }: { land: Model; outlines: Map<unknown, Outline>; signs: Decal[] }) {
        for (const model of [land, ...[...outlines.values()].flatMap(({ hover, picked }) => [hover, picked])]) {
            this.painter.forget(model);
        }
        for (const { model } of signs) this.painter.forget(model);
    }

    private words(text: string, color: string): { image: WebGLTexture; wide: number } {
        const font = '700 92px ui-sans-serif, system-ui, -apple-system, "Segoe UI", sans-serif';
        const measure = document.createElement('canvas').getContext('2d');
        if (measure) measure.font = font;
        const width = Math.min(1024, Math.ceil(measure?.measureText(text).width ?? 512) + 16);
        const image = this.painter.image(width, 128, (paper) => {
            paper.fillStyle = color;
            paper.font = font;
            paper.textAlign = 'center';
            paper.textBaseline = 'middle';
            paper.fillText(text, width / 2, 68, width - 8);
        });
        return { image, wide: width / 128 };
    }

    /** Words on a wall that faces the viewer, at most `most` wide. */
    protected front(text: string, x: number, y: number, z: number, most: number, color = '#ffffff'): Decal {
        const { image, wide } = this.words(text, color);
        const w = Math.min(most, wide * 0.78);
        return this.wall(image, x, y, z, w, w / wide);
    }

    protected wall(image: WebGLTexture, x: number, y: number, z: number, w: number, h: number): Decal {
        return this.painter.decal(image, [
            [x - w / 2, y + h / 2, z],
            [x + w / 2, y + h / 2, z],
            [x + w / 2, y - h / 2, z],
            [x - w / 2, y - h / 2, z],
        ]);
    }

    /** Words over the road, which face the traffic that comes in from the left. */
    protected over(text: string, x: number, y: number, w: number): Decal {
        const { image, wide } = this.words(text, '#ffffff');
        const h = w / wide;
        return this.painter.decal(image, [
            [x, y + h / 2, -w / 2],
            [x, y + h / 2, w / 2],
            [x, y - h / 2, w / 2],
            [x, y - h / 2, -w / 2],
        ]);
    }

    protected ground(text: string, x: number, z: number, w: number): Decal {
        const { image, wide } = this.words(text, '#6f7fb0');
        return this.lying(image, x, 0.1, z, w, w / wide);
    }

    private lying(image: WebGLTexture, x: number, y: number, z: number, w: number, h: number): Decal {
        return this.painter.decal(image, [
            [x - w / 2, y, z - h / 2],
            [x + w / 2, y, z - h / 2],
            [x + w / 2, y, z + h / 2],
            [x - w / 2, y, z + h / 2],
        ]);
    }

    /** Puts a code host's logo on its building at `x`, while `signs` are still the ones in use. */
    protected async hostLogo(signs: Decal[], host: string, index: number, x: number, inUse: () => boolean) {
        const [walls] = hostWalls(host);
        const image = await this.picture(host, walls === hostWalls('github')[0] ? '#ffffff' : null);
        if (!image || this.closed || !inUse()) return;
        const { z, high, front } = building(index);
        if (index === 0) signs.push(this.wall(image, x, 2.4, front + 0.02, 2.8, 2.8));
        signs.push(this.lying(image, x, high + 0.42, z, 3.4, 3.4));
        this.wake();
    }

    /** The logo of an agent on its truck: on both sides and on top. */
    protected async badge(agent: string) {
        if (this.badges.has(agent) || this.loading.has(agent)) return;
        this.loading.add(agent);
        const image = await this.picture(agent, null);
        if (!image || this.closed) return;
        const [back, cab] = [-1.42, 0];
        const sides: [Vec, Vec, Vec, Vec][] = [
            [
                [back, 2.36, 0.95],
                [cab, 2.36, 0.95],
                [cab, 1.06, 0.95],
                [back, 1.06, 0.95],
            ],
            [
                [cab, 2.36, -0.95],
                [back, 2.36, -0.95],
                [back, 1.06, -0.95],
                [cab, 1.06, -0.95],
            ],
            [
                [back, 2.6, -0.7],
                [cab, 2.6, -0.7],
                [cab, 2.6, 0.7],
                [back, 2.6, 0.7],
            ],
        ];
        this.badges.set(
            agent,
            sides.map((corners) => this.painter.decal(image, corners)),
        );
        this.wake();
    }

    protected picture(service: string, tint: string | null): Promise<WebGLTexture | null> {
        const svg = this.paper.logo(service);
        if (!svg) return Promise.resolve(null);
        return new Promise((done) => {
            const image = new Image();
            image.onerror = () => done(null);
            image.onload = () => {
                if (this.closed) return done(null);
                done(
                    this.painter.image(256, 256, (paper) => {
                        paper.drawImage(image, 16, 16, 224, 224);
                        if (!tint) return;
                        paper.globalCompositeOperation = 'source-in';
                        paper.fillStyle = tint;
                        paper.fillRect(0, 0, 256, 256);
                    }),
                );
            };
            image.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
        });
    }
}
