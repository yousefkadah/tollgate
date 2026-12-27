import { type ReactNode, useEffect, useMemo, useRef, useState } from 'react';

import { Icon, type IconName } from '../icons';
import { hostNames } from '../map/LoopScene';
import { RoadBox, useRoad } from '../road/RoadBox';
import { type State, everyone } from './cast';
import { landOf } from './models';
import type { Load } from './moments';
import { type Doing, type Showing, TaskStage, type World } from './TaskStage';
import { areasOf, hangsOf } from './track';

/** How much faster than on the dashboard the trucks drive here. */
const PACE = 1.6;

/** How an agent's name looks. Each has a sign of the same size, so no name moves when one of them goes on. */
const pills: Record<State, { icon: IconName | null; look: string }> = {
    ahead: { icon: null, look: 'border-rule bg-white/90 text-muted' },
    waiting: { icon: 'clock', look: 'border-rule bg-white text-ink' },
    working: { icon: null, look: 'border-live bg-white text-ink' },
    done: { icon: 'check', look: 'border-sign/40 bg-tint text-sign' },
    kept: { icon: 'lock', look: 'border-sign/40 bg-tint text-sign' },
    failed: { icon: 'stop', look: 'border-stop bg-white text-stop' },
    stopped: { icon: 'blocked', look: 'border-rule bg-white text-muted' },
    nothing: { icon: 'blocked', look: 'border-rule bg-white text-muted' },
};

const spoken: Record<State, string> = {
    ahead: 'not yet',
    waiting: 'waits',
    working: 'at work',
    done: 'done',
    kept: 'as it was last time',
    failed: 'didn’t work out',
    stopped: 'stopped',
    nothing: 'gave no answer',
};

/** The line from a name to whom it is about, where the name had to move away. */
const line = 'after:absolute after:left-(--stem-at) after:h-(--stem) after:w-px after:bg-muted/60';
const lines = { over: `${line} after:top-full`, stair: `${line} after:top-full`, under: `${line} after:bottom-full` };

const places: Record<string, string> = {
    plan: 'The plan',
    lock: 'The tests, locked',
    whole: 'Put together with the others',
    rules: 'Your rules',
    checks: 'Your checks',
    back: 'Turned back',
};

/** The task as a road: a yard for everyone who works on it, and trucks that carry the work from one to the next. */
export function TaskRoad({
    world,
    doing,
    showing,
    over = false,
    picked,
    onPick,
    onRest,
    label,
    note,
    big,
    onBig,
    instead,
}: {
    world: World;
    doing: Doing;
    showing: Showing;
    /** Whether nothing more comes of what it shows. */
    over?: boolean;
    /** The agent or the place that is picked. */
    picked: string | null;
    onPick: (key: string) => void;
    /** Called once every truck stands. */
    onRest: () => void;
    label: string;
    /** What has to be known of all one sees, such as that it is only a story. */
    note: string | null;
    /** Whether it has all the room its place on the page gives it. */
    big: boolean;
    onBig: (big: boolean) => void;
    /** What to show where the browser can't draw the road. */
    instead: ReactNode;
}) {
    const [loads, setLoads] = useState<Load[]>([]);
    const [pointed, setPointed] = useState<string | null>(null);
    const road = useRoad((paper) => new TaskStage(paper, setLoads));
    const { stage, hang } = road;
    const { track, cast } = world;
    const areas = useMemo(() => areasOf(track), [track]);
    const rests = useRef(onRest);
    rests.current = onRest;

    /** How much of the road is in the picture while the view stays with the trucks, if it does. */
    const near = () => {
        const { width } = stage.current?.camera.size ?? { width: 0 };
        if (width < 560) return 25;
        return landOf(track).half > 62 ? 95 : null;
    };

    /** How much of it is there with whoever is picked: a whole yard and its name, however low the picture is. */
    const close = () => {
        const { width, height } = stage.current?.camera.size ?? { width: 0, height: 1 };
        return width < 560 ? 22 : Math.max(52, (22 * width) / height);
    };

    useEffect(() => {
        const now = stage.current;
        if (!now) return;
        const units = near();
        if (now.build(world) && units !== null) now.toTrucks(units);
    }, [JSON.stringify(world.track), world, stage]);

    useEffect(() => {
        stage.current?.now(doing);
    }, [JSON.stringify(doing), stage]);

    // The stage knows what it shows already, so it can be told again whenever the page changes.
    useEffect(() => {
        const now = stage.current;
        if (!now) return rests.current();
        const units = near();
        const other = now.go(showing, { pace: PACE, follow: units !== null, rests: () => rests.current() });
        if (other && units !== null && picked === null) now.toTrucks(units);
    });

    useEffect(() => {
        const now = stage.current;
        if (!now) return;
        now.picked = picked;
        now.hovered = pointed;
        now.wake();
    }, [picked, pointed, stage]);

    // Who was picked comes close. Without a pick the whole road is there again.
    const first = useRef(true);
    useEffect(() => {
        const now = stage.current;
        if (!now) return;
        const units = near();
        if (picked !== null) now.visit(picked, close());
        else if (units !== null) now.toTrucks(units);
        else if (!first.current) now.look((camera) => camera.whole());
        first.current = false;
    }, [picked, stage]);

    // A flat map needs no window of its own.
    useEffect(() => {
        if (road.failed) onBig(false);
    }, [road.failed]);
    if (road.failed) return <>{instead}</>;

    const members = everyone(cast);
    const at = (key: string) => areas.find((area) => area.key === key)?.label.join();
    const aimed = pointed !== null && !members.some((member) => member.key === pointed) ? pointed : null;
    return (
        <div className={`border-y border-rule ${big ? 'min-h-40 flex-1 lg:col-span-full lg:row-start-2' : ''}`}>
            <RoadBox
                road={road}
                label={label}
                size="h-80 @3xl:h-[26rem]"
                agents={[...new Set([world.agent, ...members.map((member) => member.agent)])]}
                hosts={[world.host]}
                pointing={pointed !== null}
                onPress={(x, y) => {
                    const key = stage.current?.under(x, y);
                    if (key) onPick(key);
                }}
                onPoint={(point) => setPointed(point && (stage.current?.under(...point) ?? null))}
                big={big}
                onBig={onBig}
            >
                {note && (
                    <p className="absolute top-3 left-3 z-30 flex items-center gap-1.5 rounded-lg bg-amber px-2.5 py-1.5 text-xs font-semibold text-ink shadow-sm">
                        <Icon name="shadow" className="size-3.5" />
                        {note}
                    </p>
                )}
                {members.map(({ key, name }) => {
                    const state = doing.states[key] ?? 'ahead';
                    const { icon, look } = pills[state];
                    const on = picked === key;
                    const close = on || pointed === key;
                    const way = hangsOf(track, key);
                    return (
                        <button
                            key={key}
                            ref={hang(`at:${key}`)}
                            type="button"
                            data-at={at(key)}
                            data-first=""
                            data-hangs={way}
                            aria-pressed={on}
                            aria-label={`${name}: ${over && state === 'ahead' ? 'not reached' : spoken[state]}. ${on ? 'Hide' : 'Show'} what it got and gave`}
                            onClick={() => onPick(key)}
                            onPointerEnter={() => setPointed(key)}
                            onPointerLeave={() => setPointed(null)}
                            className={`absolute top-0 left-0 flex max-w-44 items-center gap-1 rounded-full border px-2 py-0.5 text-xs font-medium whitespace-nowrap shadow-sm will-change-transform hover:border-sign ${lines[way]} ${look} ${on ? 'ring-2 ring-sign' : ''} ${close ? 'z-20' : 'z-10'}`}
                        >
                            {icon ? (
                                <Icon name={icon} className="size-3 shrink-0" />
                            ) : (
                                <span className="flex size-3 shrink-0 items-center justify-center">
                                    <span
                                        className={`size-2 rounded-full ${state === 'working' ? 'bg-live motion-safe:animate-pulse' : 'border border-muted/50'}`}
                                    />
                                </span>
                            )}
                            <span className="truncate">{name}</span>
                        </button>
                    );
                })}
                {loads.map(({ id, at: spot, carries, tone }) => (
                    <span
                        key={id}
                        ref={hang(`truck:${id}`)}
                        data-first={tone ? '' : undefined}
                        // In a yard its agent's name says enough.
                        data-driving={spot.startsWith('yard:') && !tone ? '' : undefined}
                        className={`pointer-events-none absolute top-0 left-0 z-10 max-w-44 truncate rounded-md px-1.5 py-0.5 text-xs font-medium whitespace-nowrap shadow-sm will-change-transform ${
                            tone === 'bad'
                                ? 'bg-stop text-white'
                                : tone === 'you'
                                  ? 'bg-amber text-ink'
                                  : 'bg-ink text-white'
                        }`}
                    >
                        {carries}
                    </span>
                ))}
                {aimed && (
                    <span
                        ref={hang(`place:${aimed}`)}
                        data-at={at(aimed)}
                        data-first=""
                        className="pointer-events-none absolute top-0 left-0 z-20 rounded-lg bg-ink px-2 py-1 text-xs font-medium whitespace-nowrap text-white shadow"
                    >
                        {places[aimed] ??
                            (aimed.startsWith('join:')
                                ? 'Put together by Tollgate'
                                : aimed === 'garage'
                                  ? world.name
                                  : aimed === 'gate'
                                    ? world.gate
                                    : (hostNames[world.host] ?? 'Where it goes'))}
                    </span>
                )}
            </RoadBox>
        </div>
    );
}
