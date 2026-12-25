import { Camera } from './camera';
import {
    DOOR,
    GROUND,
    arm,
    beam,
    block,
    building,
    hostWalls,
    lampsOf,
    land,
    outline,
    person,
    pickedRing,
    robot,
    truck,
    waitsRing,
} from './models';
import { type Decal, type Model, Painter, STILL, type Thing } from './painter';
import {
    ARCH,
    type Area,
    BAYS,
    EDGE,
    GATE,
    HALL,
    HOST_X,
    LOT,
    type Layout,
    type PlaceKey,
    type Spot,
    areaAt,
    areasOf,
    garageX,
    inside,
    place,
    spotsAt,
} from './places';
import type { RoadRun } from './runs';
import { type Vec, at } from './shapes';
import { Fleet } from './traffic';

export type Hit = { run: number } | { place: PlaceKey };

export interface Garage {
    id: number;
    name: string;
    color: string;
}

interface World {
    layout: Layout;
    garages: Garage[];
    runs: RoadRun[];
}

interface Built {
    key: string;
    land: Model;
    areas: Area[];
    outlines: Map<PlaceKey, { hover: Model; picked: Model }>;
    signs: Decal[];
    lamps: [number, number][];
}

/** How close to a truck a press has to be, in pixels. */
const REACH = 30;
/** How often a road on which nothing drives is drawn again, so its people and water still move. */
const QUIET_MS = 60;

/**
 * The road in a picture of its own: it keeps the trucks and the view moving, and says what is
 * under the pointer. It draws only while there is something to see.
 */
export class Stage {
    readonly camera = new Camera();
    readonly fleet = new Fleet();
    /** The spots of the runs that found one. */
    spots: Map<number, Spot> = new Map();
    /** What is picked, and what the pointer is on. */
    picked: Hit | null = null;
    hovered: Hit | null = null;
    dark = false;

    private world: World | null = null;
    private built: Built | null = null;
    private readonly models;
    private readonly blocks: Model[];
    private readonly trucks = new Map<string, Model>();
    private readonly badges = new Map<string, Decal[]>();
    private readonly loading = new Set<string>();
    private night = 0;
    private time = 0;
    private lift = 0;
    private passes = 0;
    private following = false;
    private last = 0;
    private asked = 0;
    private seen = true;
    private closed = false;

    private constructor(
        private readonly canvas: HTMLCanvasElement,
        private readonly painter: Painter,
        /** A service's logo as an SVG document. */
        private readonly logo: (service: string) => string | null,
        /** Whether this person asked for less motion. */
        private readonly calm: boolean,
        private readonly drawn: () => void,
    ) {
        this.models = {
            robot: painter.model(robot()),
            person: painter.model(person()),
            arm: painter.model(arm()),
            waits: painter.model(waitsRing()),
            picked: painter.model(pickedRing()),
            beam: painter.model(beam('#7692ff')),
        };
        this.blocks = ['#1b2cc1', '#5fd0c5', '#7692ff', '#abd2fa'].map((color) => painter.model(block(color)));
    }

    static on(
        canvas: HTMLCanvasElement,
        logo: (service: string) => string | null,
        calm: boolean,
        drawn: () => void,
    ): Stage | null {
        const painter = Painter.on(canvas);
        return painter && new Stage(canvas, painter, logo, calm, drawn);
    }

    close() {
        this.closed = true;
        cancelAnimationFrame(this.asked);
        this.painter.close();
    }

    resize(width: number, height: number) {
        const sharp = Math.min(window.devicePixelRatio || 1, 2);
        this.canvas.width = Math.round(width * sharp);
        this.canvas.height = Math.round(height * sharp);
        this.camera.resize(width, height);
        // Setting its size empties the picture, so it is drawn at once.
        if (this.world) this.frame();
        this.wake();
    }

    /** Whether anyone can see the picture now. */
    show(seen: boolean) {
        this.seen = seen;
        this.wake();
    }

    /**
     * Sends every truck to where its run is now. A run that is new comes from `from`, or else out
     * of its project's garage; the first time every other one simply stands where it is.
     */
    update(world: World, from?: (run: RoadRun) => Spot | null) {
        const first = this.world === null;
        this.world = world;
        this.build(world);
        this.spots = place(world.runs, world.layout, this.spots);
        const runs = new Map(world.runs.map((run) => [run.id, run]));
        this.fleet.send(
            this.spots,
            (id) => {
                const run = runs.get(id)!;
                return from?.(run) ?? (first ? null : inside(run.project, world.layout));
            },
            this.calm,
        );
        for (const { agent } of world.runs) void this.badge(agent);
        this.wake();
    }

    /** Brings a run's truck close, and stays with it while it drives. */
    follow(id: number, zoom: number) {
        const truck = this.fleet.trucks.get(id);
        if (!truck) return;
        this.following = true;
        this.camera.goTo(truck.x, truck.z, Math.max(this.camera.aim.zoom, zoom));
        this.wake();
    }

    visit(key: PlaceKey, zoom: number) {
        const area = this.built?.areas.find((one) => one.key === key);
        if (!area) return;
        const [west, north, east, south] = area.ground;
        this.following = false;
        this.camera.goTo((west + east) / 2, (north + south) / 2, zoom);
        this.wake();
    }

    /** Lets go of the truck it stayed with. */
    look(how: (camera: Camera) => void) {
        this.following = false;
        how(this.camera);
        this.wake();
    }

    areas(): Area[] {
        return this.built?.areas ?? [];
    }

    /** What is at a pixel of the picture: the closest truck, or else the place. */
    under(x: number, y: number): Hit | null {
        let best: { id: number; far: number } | null = null;
        const reach = REACH * Math.max(1, Math.min(1.8, this.camera.view.zoom));
        for (const truck of this.fleet.trucks.values()) {
            const [px, py] = this.camera.onScreen(truck.x, 1.2, truck.z);
            const far = Math.hypot(px - x, py - y);
            if (far < reach && (!best || far < best.far)) best = { id: truck.id, far };
        }
        if (best) return { run: best.id };
        const ground = this.camera.onGround(x, y);
        const key = ground && this.built && areaAt(this.built.areas, ...ground);
        return key ? { place: key } : null;
    }

    wake() {
        if (this.closed || !this.seen || this.asked) return;
        this.asked = requestAnimationFrame((now) => this.tick(now));
    }

    private tick(now: number) {
        this.asked = 0;
        if (this.closed || !this.seen || !this.world) return;
        const seconds = Math.min(0.1, Math.max(0, (now - this.last) / 1000));
        this.last = now;
        const busy = this.move(seconds);
        this.frame();
        if (busy) {
            this.wake();
        } else if (!this.calm) {
            // People and water move slowly enough for fewer pictures.
            this.asked = window.setTimeout(() => {
                this.asked = 0;
                this.wake();
            }, QUIET_MS);
        }
    }

    /** Moves everything on. Returns whether something moves that has to look smooth. */
    private move(seconds: number): boolean {
        this.time += seconds;
        const before = new Map([...this.fleet.trucks].map(([id, { x }]) => [id, x]));
        const driving = this.fleet.drive(seconds);
        let opens = false;
        for (const truck of this.fleet.trucks.values()) {
            const was = before.get(truck.id) ?? truck.x;
            if (was < ARCH - 2 && truck.x >= ARCH - 2) this.passes = 1;
            if (truck.legs.length > 0 && Math.abs(truck.z) < EDGE && truck.x > GATE - 4.6 && truck.x < GATE + 3) {
                opens = this.world!.runs.some(
                    (run) => run.id === truck.id && (run.station === 'bridge' || run.station === 'host'),
                );
            }
        }
        const toward = (value: number, goal: number, rate: number) =>
            Math.abs(goal - value) < 0.004 ? goal : value + (goal - value) * (1 - Math.exp(-rate * seconds));
        const [lift, night] = [this.lift, this.night];
        this.lift = toward(this.lift, opens ? 1 : 0, opens ? 9 : 3);
        this.night = this.calm ? (this.dark ? 1 : 0) : toward(this.night, this.dark ? 1 : 0, 2.6);
        this.passes = Math.max(0, this.passes - seconds * 1.6);
        const followed = this.following && this.picked && 'run' in this.picked && this.picked.run;
        const truck = followed ? this.fleet.trucks.get(followed) : undefined;
        if (truck) this.camera.goTo(truck.x, truck.z, this.camera.aim.zoom);
        const looking = this.camera.move(seconds, this.calm);
        return driving || looking || lift !== this.lift || night !== this.night || this.passes > 0;
    }

    /** How high above the ground a run's name hangs. */
    static readonly NAME = 3.3;

    private frame() {
        const { built, world, painter, models } = this;
        if (!built || !world) return;
        const things: Thing[] = [{ model: built.land, where: STILL }];
        const decals = built.signs.map((decal) => ({ decal, where: STILL }));
        const bob = this.calm ? 0 : 1;
        const wave = (speed: number, by = 0) => Math.sin(this.time * speed + by) * bob;
        const runs = new Map(world.runs.map((run) => [run.id, run]));
        const picked = this.picked && 'run' in this.picked ? this.picked.run : null;
        const hovered = this.hovered && 'run' in this.hovered ? this.hovered.run : null;

        for (const one of this.fleet.trucks.values()) {
            const run = runs.get(one.id);
            if (!run || one.z < DOOR - 1.4) continue;
            const where = at(one.x, 0, one.z, one.turn);
            things.push({ model: this.truck(this.colorOf(run.project)), where });
            for (const decal of this.badges.get(run.agent) ?? []) decals.push({ decal, where });
            const ground = at(one.x, 0, one.z);
            if (run.yours) things.push({ model: models.waits, where: ground, flat: true });
            if (one.id === picked || one.id === hovered) {
                things.push({
                    model: models.picked,
                    where: at(one.x, 0.02, one.z, 0, 0, run.yours ? 1.14 : 1),
                    flat: true,
                });
            }
            if (run.station === 'sandbox' && one.legs.length === 0 && run.status === 'running') {
                this.work(things, one.id, one.x);
            }
        }
        for (const [x, turn] of [
            [HALL - 2.4, 0.5],
            [HALL + 2.3, -0.5],
        ]) {
            const checking = world.runs.some((run) => run.station === 'checks');
            const y = checking ? Math.abs(wave(4, x)) * 0.08 : 0;
            things.push({ model: models.robot, where: at(x, y, EDGE + 1.7, turn + Math.PI) });
        }
        const waits = world.runs.some((run) => run.yours && run.station === 'gate');
        const keeper: [number, number] = [GATE - 2.6, EDGE + 1.5];
        things.push({
            model: models.person,
            where: at(keeper[0], waits ? Math.abs(wave(2.6)) * 0.1 : 0, keeper[1], -0.6),
        });
        if (waits) {
            const size = 0.36 + 0.05 * wave(2.6);
            things.push({ model: models.waits, where: at(keeper[0], 0, keeper[1], 0, 0, size), flat: true });
        }
        things.push({ model: models.arm, where: at(GATE - 1.7, 1.02, EDGE + 0.1, 0, this.lift * 1.32) });
        things.push({ model: models.arm, where: at(GATE - 1.7, 1.02, -EDGE - 0.1, Math.PI) });
        if (this.passes > 0.02 && !this.calm) things.push({ model: models.beam, where: STILL, flat: true });
        for (const [hit, look] of [
            [this.hovered, 'hover'],
            [this.picked, 'picked'],
        ] as const) {
            const line = hit && 'place' in hit ? built.outlines.get(hit.place)?.[look] : undefined;
            if (line) things.push({ model: line, where: STILL, flat: true });
        }
        painter.draw({
            view: this.camera.matrix,
            night: this.night,
            time: this.calm ? 0 : this.time,
            ground: GROUND,
            lamps: built.lamps,
            things,
            decals,
        });
        this.drawn();
    }

    /** A robot that carries blocks to what it builds. */
    private work(things: Thing[], id: number, x: number) {
        const { models, blocks } = this;
        const bob = this.calm ? 0 : 1;
        const side = Math.sin(this.time * 0.55 + id) * 0.5 + 0.5;
        const hop = Math.abs(Math.sin(this.time * 5 + id)) * 0.07 * bob;
        things.push({
            model: models.robot,
            where: at(x + 1.4 + side * 0.4 * bob, hop, 11.4 - side * 3.2 * bob, 0.5 + side),
        });
        const done = this.calm ? 5 : Math.floor((this.time * 0.5 + id * 1.7) % 7);
        for (let k = 0; k < done; k++) {
            const where = at(x - 1.9 + (k % 3) * 0.8, 0.05 + Math.floor(k / 3) * 0.5, 12.1);
            things.push({ model: blocks[(k + id) % blocks.length], where });
        }
    }

    private colorOf(project: number): string {
        return this.world?.garages.find((garage) => garage.id === project)?.color ?? '#4b5678';
    }

    private truck(color: string): Model {
        const known = this.trucks.get(color) ?? this.painter.model(truck(color));
        this.trucks.set(color, known);
        return known;
    }

    private build({ layout, garages }: World) {
        const shown = layout.garages.map((id) => garages.find((garage) => garage.id === id)!);
        const key = JSON.stringify([shown, layout.hosts]);
        if (this.built?.key === key) return;
        const { painter } = this;
        if (this.built) {
            const { land: old, outlines, signs } = this.built;
            painter.forget(old);
            for (const { hover, picked } of outlines.values())
                [hover, picked].forEach((model) => painter.forget(model));
            for (const { model } of signs) painter.forget(model);
        }
        const areas = areasOf(layout);
        const signs: Decal[] = [
            this.over('Your rules', ARCH - 0.47, 4.7, 3.4),
            this.over('Your gate', GATE - 1.83, 5.5, 4.4),
            this.front('Checks', HALL, 4.35, EDGE + 0.92, 3),
            this.front('Your gate', GATE, 5.5, EDGE + 1.52, 3.4),
            this.ground('Sandboxes', (BAYS[0] + BAYS[BAYS.length - 1]) / 2, 14.4, 9),
            this.ground('Turned back', LOT.x, 14.2, 8),
        ];
        shown.forEach(({ name }, index) => {
            signs.push(this.front(name, garageX(index, shown.length), 3.42, DOOR + 0.26, 3.4, '#091540'));
        });
        const built: Built = {
            key,
            areas,
            signs,
            land: painter.model(
                land(
                    layout,
                    shown.map(({ color }) => color),
                ),
            ),
            lamps: lampsOf(layout),
            outlines: new Map(
                areas.map((area) => [
                    area.key,
                    {
                        hover: painter.model(outline(area.ground, false)),
                        picked: painter.model(outline(area.ground, true)),
                    },
                ]),
            ),
        };
        this.built = built;
        layout.hosts.forEach((host, index) => void this.hostLogo(built, host, index));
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
    private front(text: string, x: number, y: number, z: number, most: number, color = '#ffffff'): Decal {
        const { image, wide } = this.words(text, color);
        const w = Math.min(most, wide * 0.78);
        const h = w / wide;
        return this.wall(image, x, y, z, w, h);
    }

    private wall(image: WebGLTexture, x: number, y: number, z: number, w: number, h: number): Decal {
        return this.painter.decal(image, [
            [x - w / 2, y + h / 2, z],
            [x + w / 2, y + h / 2, z],
            [x + w / 2, y - h / 2, z],
            [x - w / 2, y - h / 2, z],
        ]);
    }

    /** Words over the road, which face the traffic that comes in from the left. */
    private over(text: string, x: number, y: number, w: number): Decal {
        const { image, wide } = this.words(text, '#ffffff');
        const h = w / wide;
        return this.painter.decal(image, [
            [x, y + h / 2, -w / 2],
            [x, y + h / 2, w / 2],
            [x, y - h / 2, w / 2],
            [x, y - h / 2, -w / 2],
        ]);
    }

    private ground(text: string, x: number, z: number, w: number): Decal {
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

    private async hostLogo(built: Built, host: string, index: number) {
        const [walls] = hostWalls(host);
        const image = await this.picture(host, walls === hostWalls('github')[0] ? '#ffffff' : null);
        if (!image || this.closed || this.built !== built) return;
        const { z, high, front } = building(index);
        if (index === 0) built.signs.push(this.wall(image, HOST_X, 2.4, front + 0.02, 2.8, 2.8));
        built.signs.push(this.lying(image, HOST_X, high + 0.42, z, 3.4, 3.4));
        this.wake();
    }

    /** The logo of an agent on its truck: on both sides and on top. */
    private async badge(agent: string) {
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

    private picture(service: string, tint: string | null): Promise<WebGLTexture | null> {
        const svg = this.logo(service);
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

    /** The spots a run could have at a station, for one that comes from there. */
    spotsAt(station: RoadRun['station'], run: RoadRun): Spot[] {
        return this.world ? spotsAt(station, this.world.layout, run) : [];
    }
}
