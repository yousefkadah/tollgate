import { Camera } from './camera';
import { DOOR, beam, lampsOf, land } from './models';
import { type Decal, type Model, STILL, type Thing } from './painter';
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
    areasOf,
    garageX,
    inside,
    place,
    pressed,
    spotsAt,
} from './places';
import type { RoadRun } from './runs';
import { type Outline, type Paper, Scene, type Shown, toward } from './scene';
import { at } from './shapes';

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
    outlines: Map<PlaceKey, Outline>;
    signs: Decal[];
    lamps: [number, number][];
}

/** How close to a truck a press has to be, in pixels. */
const REACH = 30;

/** The dashboard's road: a truck for each run, and it says what is under the pointer. */
export class Stage extends Scene {
    /** The spots of the runs that found one. */
    spots: Map<number, Spot> = new Map();
    /** What is picked, and what the pointer is on. */
    picked: Hit | null = null;
    hovered: Hit | null = null;

    private world: World | null = null;
    private built: Built | null = null;
    private readonly beam: Model;
    private lift = 0;
    private passes = 0;
    private following = false;

    constructor(paper: Paper) {
        super(paper, new Camera());
        this.beam = this.painter.model(beam('#7692ff'));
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
        super.look(how);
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
        const area = this.built && pressed(this.built.areas, this.camera.ray(x, y));
        return area ? { place: area.key } : null;
    }

    protected move(seconds: number): boolean {
        const before = new Map([...this.fleet.trucks].map(([id, { x }]) => [id, x]));
        const driving = this.fleet.drive(seconds);
        let opens = false;
        for (const truck of this.fleet.trucks.values()) {
            const was = before.get(truck.id) ?? truck.x;
            if (was < ARCH - 2 && truck.x >= ARCH - 2) this.passes = 1;
            if (truck.legs.length > 0 && Math.abs(truck.z) < EDGE && truck.x > GATE - 4.6 && truck.x < GATE + 3) {
                opens = !!this.world?.runs.some(
                    (run) => run.id === truck.id && (run.station === 'bridge' || run.station === 'host'),
                );
            }
        }
        const lift = this.lift;
        this.lift = toward(this.lift, opens ? 1 : 0, opens ? 9 : 3, seconds);
        this.passes = Math.max(0, this.passes - seconds * 1.6);
        const followed = this.following && this.picked && 'run' in this.picked && this.picked.run;
        const truck = followed ? this.fleet.trucks.get(followed) : undefined;
        if (truck) this.camera.goTo(truck.x, truck.z, this.camera.aim.zoom);
        return driving || lift !== this.lift || this.passes > 0;
    }

    protected shown(): Shown | null {
        const { built, world, models } = this;
        if (!built || !world) return null;
        const things: Thing[] = [{ model: built.land, where: STILL }];
        const decals = built.signs.map((decal) => ({ decal, where: STILL }));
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
                things.push(...this.building(one.id, one.x));
            }
        }
        const checking = world.runs.some((run) => run.station === 'checks');
        const waits = world.runs.some((run) => run.yours && run.station === 'gate');
        things.push(
            ...this.checkers(HALL, checking),
            ...this.waiting(GATE - 2.6, EDGE + 1.5, waits),
            ...this.barriers(GATE, this.lift),
        );
        if (this.passes > 0.02 && !this.calm) things.push({ model: this.beam, where: STILL, flat: true });
        for (const [hit, look] of [
            [this.hovered, 'hover'],
            [this.picked, 'picked'],
        ] as const) {
            const line = hit && 'place' in hit ? built.outlines.get(hit.place)?.[look] : undefined;
            if (line) things.push({ model: line, where: STILL, flat: true });
        }
        return { land: LAND, lamps: built.lamps, things, decals };
    }

    private colorOf(project: number): string {
        return this.world?.garages.find((garage) => garage.id === project)?.color ?? '#4b5678';
    }

    private build({ layout, garages }: World) {
        const shown = layout.garages.map((id) => garages.find((garage) => garage.id === id)!);
        const key = JSON.stringify([shown, layout.hosts]);
        if (this.built?.key === key) return;
        if (this.built) this.clear(this.built);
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
            land: this.painter.model(
                land(
                    layout,
                    shown.map(({ color }) => color),
                ),
            ),
            lamps: lampsOf(layout),
            outlines: this.outlinesOf(areas),
        };
        this.built = built;
        layout.hosts.forEach(
            (host, index) => void this.hostLogo(signs, host, index, HOST_X, () => this.built === built),
        );
    }

    /** The spots a run could have at a station, for one that comes from there. */
    spotsAt(station: RoadRun['station'], run: RoadRun): Spot[] {
        return this.world ? spotsAt(station, this.world.layout, run) : [];
    }
}

/** The ground of the dashboard's road. */
const LAND = { x: 12.4, half: 37 };
