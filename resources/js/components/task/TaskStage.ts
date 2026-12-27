import { Camera } from '../road/camera';
import { DOOR, STOP, beam, waitsRing } from '../road/models';
import { type Decal, type Model, STILL, type Thing } from '../road/painter';
import { EDGE, pressed } from '../road/places';
import { type Outline, type Paper, Scene, type Shown, toward } from '../road/scene';
import { at } from '../road/shapes';
import { type Cast, type State, everyone } from './cast';
import { BOARD, type Look, OVER, agentIn, board, lampsFor, landFor, landOf, padlock, reachOf, screen } from './models';
import { type Load, type Moment, endOf, played } from './moments';
import { type Area, BEFORE_GATE, type Desk, type Track, areasOf, spotOf } from './track';

/** A task's road, and whose it is. */
export interface World extends Look {
    track: Track;
    cast: Cast;
    /** The project's name, over its garage. */
    name: string;
    /** Who made the change, for the logo on its truck. */
    agent: string;
    /** What stands on the gate: whether it is that of whoever looks at it. */
    gate: string;
}

/** How everyone stands at a moment. */
export interface Doing {
    states: Record<string, State>;
    /** Where a person is waited for. */
    waits: 'plan' | 'gate' | null;
    checking: boolean;
}

/** A moment of a story, to go to. */
export interface Showing {
    /** Which story it is: the run's own, or one of what could happen. */
    story: string;
    moments: Moment[];
    index: number;
    /** Where the trucks are before the first moment, when that isn't the garage. */
    first?: Load[];
    /** Whether time went on, so everything on the way there is shown. */
    on: boolean;
}

export interface How {
    /** How much faster than on the dashboard the trucks drive. */
    pace: number;
    /** Whether the view stays with them. */
    follow: boolean;
    /** Called once every truck stands where the moment has it. */
    rests: () => void;
}

interface Built {
    key: string;
    land: Model;
    areas: Area[];
    outlines: Map<string, Outline>;
    signs: Decal[];
    /** The lead's plan, on its board. */
    plan: Decal | null;
    lamps: [number, number][];
}

/** The road of one task, with everyone who works on it. */
export class TaskStage extends Scene {
    /** The agent or the place that is picked, and the one the pointer is on. */
    picked: string | null = null;
    hovered: string | null = null;

    private world: World | null = null;
    private built: Built | null = null;
    private doing: Doing = { states: {}, waits: null, checking: false };
    private loads: Load[] = [];
    /** What the trucks still have to do. */
    private way: (How & { frames: Load[][] }) | null = null;
    private told: { story: string; key: string; end: string } | null = null;
    private lift = { plan: 0, gate: 0 };
    private passes = 0;
    private readonly agents = new Map<State, Model>();
    private readonly own;

    constructor(
        paper: Paper,
        /** Called with what the trucks carry, whenever that changes. */
        private readonly changed: (loads: Load[]) => void,
    ) {
        super(paper, new Camera());
        const { painter } = this;
        this.own = {
            board: painter.model(board()),
            open: painter.model(padlock(false)),
            shut: painter.model(padlock(true)),
            off: painter.model(screen('#33406f')),
            on: painter.model(screen('#eef4ff')),
            bad: painter.model(waitsRing(STOP)),
            beam: painter.model(beam('#7692ff', 0)),
        };
    }

    /** Puts up the road, unless it is the one that stands there. Returns whether it is a new one. */
    build(world: World): boolean {
        const { track, cast, name, color, host, own } = world;
        this.world = world;
        const key = JSON.stringify([track, name, color, host, own, world.gate, cast.readers.map(({ agent }) => agent)]);
        void this.badge(world.agent);
        if (this.built?.key === key) return false;
        if (this.built) {
            this.clear(this.built);
            if (this.built.plan) this.painter.takeDown(this.built.plan);
        }
        const areas = areasOf(track);
        const { plan, lock, arch, joins, whole, hall, gate, lot, garage } = track;
        const houses = [...joins, whole].filter((x) => x !== null);
        const signs: Decal[] = [
            this.front(name, garage, 3.42, DOOR + 0.26, 3.4, '#091540'),
            this.over('Your rules', arch - 0.47, 4.7, 3.4),
            this.ground('Turned back', lot, 14.2, 6),
            ...(plan === null ? [] : [this.over('The plan', plan - 0.27, 3.88, 2.6)]),
            ...(lock === null ? [] : [this.over('Tests locked', lock - 0.27, 3.88, 3.9)]),
            ...houses.map((x) => this.front('Put together', x, 2.52, 3.1, 3.9, '#091540')),
            ...(hall === null ? [] : [this.front('Checks', hall, 4.35, EDGE + 0.92, 3)]),
            ...(gate === null
                ? []
                : [this.over(world.gate, gate - 1.83, 5.5, 4.4), this.front(world.gate, gate, 5.5, EDGE + 1.52, 3.4)]),
        ];
        const lead = track.yards.find((yard) => yard.key === 'lead');
        const built: Built = {
            key,
            areas,
            signs,
            land: this.painter.model(landFor(track, world)),
            lamps: lampsFor(track),
            // Only a sandbox has walls.
            outlines: this.outlinesOf(
                areas.map((area) =>
                    !own && track.yards.some((yard) => yard.key === area.key) ? { ...area, high: 0.63 } : area,
                ),
            ),
            plan: lead ? this.drawing(cast, lead.x) : null,
        };
        this.built = built;
        if (track.host !== null) void this.hostLogo(signs, host, 0, track.host, () => this.built === built);
        for (const desk of track.desks) void this.deskLogo(built, desk);
        this.camera.over(reachOf(track));
        // What drove on the old road stands at the same place on the new one.
        this.put(this.loads, true);
        this.wake();
        return true;
    }

    /** Whose agent sits at a desk, on its front. */
    private async deskLogo(built: Built, { key, x, z }: Desk) {
        const reader = this.world?.cast.readers.find((one) => one.key === key);
        const image = reader && (await this.picture(reader.agent, null));
        if (!image || this.closed || this.built !== built) return;
        built.signs.push(this.wall(image, x, 0.4, z + 0.97, 0.68, 0.68));
        this.wake();
    }

    now(doing: Doing) {
        this.doing = doing;
        this.wake();
    }

    /** Shows a moment, unless it is the one that is shown already. Returns whether it is another one. */
    go({ story, moments, index, first, on }: Showing, how: How): boolean {
        const { key } = moments[index];
        const end = JSON.stringify(endOf(moments[index]));
        const same = this.told?.story === story;
        if (same && this.told?.key === key && this.told.end === end) return false;
        const from = same ? moments.findIndex((moment) => moment.key === this.told?.key) : -1;
        const { start, frames } = played(moments, from === -1 ? null : from, index, on, first);
        this.told = { story, key, end };
        if (start) this.put(start, true);
        // The same moment can end elsewhere than it did, such as for a change that is refused.
        const next = from === index ? [endOf(moments[index])] : frames;
        if (this.calm && next.length > 0) this.put(next[next.length - 1], true);
        this.way = { ...how, frames: this.calm ? [] : [...next] };
        this.wake();
        return true;
    }

    look(how: (camera: Camera) => void) {
        if (this.way) this.way.follow = false;
        super.look(how);
    }

    /** Brings an agent, a place or a truck close. */
    visit(key: string, units: number) {
        const ground = this.built?.areas.find((area) => area.key === key)?.ground;
        if (!ground) return;
        const [west, north, east, south] = ground;
        this.lookAt((west + east) / 2, (north + south) / 2, this.camera.zoomFor(units));
        this.wake();
    }

    /** Goes to where the trucks are. */
    toTrucks(units: number) {
        const [x, z] = this.middle([...this.fleet.trucks.values()]);
        this.lookAt(x, z, this.camera.zoomFor(units));
        this.wake();
    }

    /** Has a place in the middle, with some of the road beside it. */
    private lookAt(x: number, z: number, zoom: number) {
        this.camera.goTo(x, z * 0.6, zoom, OVER);
    }

    private middle(trucks: { x: number; z: number }[]): [number, number] {
        const sum = trucks.reduce(([x, z], truck) => [x + truck.x, z + truck.z], [0, 0]);
        return trucks.length === 0 ? [0, 0] : [sum[0] / trucks.length, sum[1] / trucks.length];
    }

    /** The agent or the place at a pixel of the picture. */
    under(x: number, y: number): string | null {
        return (this.built && pressed(this.built.areas, this.camera.ray(x, y))?.key) ?? null;
    }

    private put(loads: Load[], still: boolean) {
        const track = this.world?.track;
        if (!track) return;
        const from = new Map(loads.map((load) => [load.id, load.from ?? 'inside']));
        if (still) this.fleet.trucks.clear();
        this.fleet.send(
            new Map(loads.map((load) => [load.id, spotOf(track, load.at)])),
            (id) => spotOf(track, from.get(id)!),
            still,
        );
        this.loads = loads;
        this.changed(loads);
    }

    protected move(seconds: number): boolean {
        const { track } = this.world ?? {};
        const { way } = this;
        if (!track) return false;
        const before = new Map([...this.fleet.trucks].map(([id, { x }]) => [id, x]));
        // One that gets there now is still followed to where it stands.
        const followed = [...this.fleet.trucks.values()].filter((truck) => truck.legs.length > 0);
        const driving = this.fleet.drive(seconds * (way?.pace ?? 1));
        const lifts = { plan: false, gate: false };
        for (const truck of this.fleet.trucks.values()) {
            const { x, z, legs } = truck;
            const was = before.get(truck.id) ?? x;
            if (z > 0 && was < track.arch - 2 && x >= track.arch - 2) this.passes = 1;
            // A barrier goes up for whoever drives on, not for one that turns around.
            const through = (from: number | null, to: number) =>
                from !== null && legs.length > 0 && z > 0 && z < EDGE && x > from && x < to;
            if (through(track.plan && track.plan - 2.7, track.plan! + 2.6)) lifts.plan = true;
            if (through(track.gate && track.gate - BEFORE_GATE + 0.2, track.gate! + 3)) lifts.gate = true;
        }
        const old = this.lift;
        const lift = (key: 'plan' | 'gate') => toward(old[key], lifts[key] ? 1 : 0, lifts[key] ? 11 : 4, seconds);
        this.lift = { plan: lift('plan'), gate: lift('gate') };
        this.passes = Math.max(0, this.passes - seconds * 1.6);
        if (way && !driving) {
            const next = way.frames.shift();
            if (next) {
                this.put(next, false);
            } else {
                this.way = null;
                way.rests();
            }
        }
        if (way?.follow && followed.length > 0) {
            const [x, z] = this.middle(followed);
            this.lookAt(x, z, this.camera.aim.zoom);
        }
        const moves = old.plan !== this.lift.plan || old.gate !== this.lift.gate;
        return driving || this.way !== null || moves || this.passes > 0;
    }

    protected shown(): Shown | null {
        const { built, world, models, own, doing } = this;
        if (!built || !world) return null;
        const { track, cast } = world;
        const things: Thing[] = [{ model: built.land, where: STILL }];
        const decals = built.signs.map((decal) => ({ decal, where: STILL }));
        const stands = new Set<string>();

        for (const load of this.loads) {
            const one = this.fleet.trucks.get(load.id);
            if (!one || one.z < DOOR - 1.4) continue;
            const where = at(one.x, 0, one.z, one.turn);
            things.push({ model: this.truck(world.color), where });
            for (const decal of this.badges.get(world.agent) ?? []) decals.push({ decal, where });
            if (load.tone) {
                const ring = load.tone === 'bad' ? own.bad : models.waits;
                things.push({ model: ring, where: at(one.x, 0, one.z), flat: true });
            }
            if (one.legs.length === 0) stands.add(load.at);
        }

        const state = (key: string) => doing.states[key] ?? 'ahead';
        everyone(cast).forEach((member, index) => {
            const yard = track.yards.find((one) => one.key === member.key);
            const desk = track.desks.find((one) => one.key === member.key);
            const works = state(member.key) === 'working';
            if (yard && member.role === 'lead') {
                things.push(...this.planning(yard.x, state('lead')));
                if (built.plan && state('lead') === 'done') decals.push({ decal: built.plan, where: STILL });
            } else if (yard) {
                const side = yard.north ? -1 : 1;
                const there = works && stands.has(`yard:${member.key}`);
                if (there) things.push(...this.building(index, yard.x, side));
                else things.push({ model: this.agent(state(member.key)), where: at(yard.x + 1.9, 0, 11.4 * side) });
            } else if (desk) {
                things.push(...this.reading(state(member.key), desk, index));
            }
        });

        const { plan, lock, hall, gate, arch } = track;
        if (plan !== null) {
            things.push({ model: models.arm, where: at(plan, 1.02, EDGE + 0.1, 0, this.lift.plan * 1.32) });
            things.push(...this.waiting(plan - 1.3, EDGE + 1.2, doing.waits === 'plan'));
        }
        if (lock !== null) {
            const writer = cast.crews.flat().find((member) => member.role === 'tests');
            const shut = writer !== undefined && ['done', 'kept'].includes(state(writer.key));
            things.push({ model: shut ? own.shut : own.open, where: at(lock, 4.25, 0, -0.35) });
        }
        if (hall !== null) things.push(...this.checkers(hall, doing.checking));
        if (gate !== null) {
            things.push(...this.waiting(gate - 2.6, EDGE + 1.5, doing.waits === 'gate'));
            things.push(...this.barriers(gate, this.lift.gate));
        }
        if (this.passes > 0.02 && !this.calm) things.push({ model: own.beam, where: at(arch, 0, 0), flat: true });
        for (const [key, look] of [
            [this.hovered, 'hover'],
            [this.picked, 'picked'],
        ] as const) {
            const line = key === null ? undefined : built.outlines.get(key)?.[look];
            if (line) things.push({ model: line, where: STILL, flat: true });
        }
        return { land: landOf(track), lamps: built.lamps, things, decals };
    }

    private agent(state: State): Model {
        const known = this.agents.get(state) ?? this.painter.model(agentIn(state));
        this.agents.set(state, known);
        return known;
    }

    /** The lead at its board, which walks along it while it plans. */
    private planning(x: number, state: State): Thing[] {
        const works = state === 'working';
        const by = works ? this.wave(0.9) * 1.1 : 1.7;
        const hop = works ? Math.abs(this.wave(5)) * 0.06 : 0;
        return [
            { model: this.own.board, where: at(x - 0.3, 0, BOARD.z) },
            { model: this.agent(state), where: at(x + by, hop, 12.3, works ? Math.PI - 0.4 : -0.2) },
        ];
    }

    /** An agent at its desk. Its screen is on once the change is there. */
    private reading(state: State, { x, z }: Desk, index: number): Thing[] {
        const hop = state === 'working' ? Math.abs(this.wave(3.4, index)) * 0.07 : 0;
        const { on, off } = this.own;
        return [
            { model: this.agent(state), where: at(x, hop, z - 0.45) },
            { model: ['ahead', 'waiting'].includes(state) ? off : on, where: at(x, 0.98, z + 0.625), flat: true },
        ];
    }

    /** The plan as the lead drew it: a box for each agent, and those who work at the same time below each other. */
    private drawing({ crews }: Cast, x: number): Decal {
        const [width, height] = [360, 170];
        const image = this.painter.image(width, height, (paper) => {
            const column = (width - 24) / Math.max(1, crews.length);
            const wide = Math.min(74, column - 14);
            crews.forEach((crew, index) => {
                const middle = 12 + column * (index + 0.5);
                const row = Math.min(52, (height - 16) / crew.length);
                if (index > 0) {
                    paper.fillStyle = '#97a5d4';
                    paper.fillRect(middle - column + wide / 2 + 2, height / 2 - 2, column - wide - 4, 4);
                }
                crew.forEach(({ role }, place) => {
                    const top = height / 2 + (place - crew.length / 2) * row + 4;
                    paper.fillStyle = role === 'tests' ? '#1b2cc1' : '#7692ff';
                    paper.beginPath();
                    paper.roundRect(middle - wide / 2, top, wide, row - 8, 7);
                    paper.fill();
                });
            });
        });
        return this.wall(image, x - 0.3, BOARD.up + BOARD.high / 2, BOARD.z + 0.08, BOARD.wide - 0.3, BOARD.high - 0.2);
    }
}
