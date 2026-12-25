import { usePage } from '@inertiajs/react';
import { type PointerEvent, type ReactNode, useEffect, useMemo, useRef, useState } from 'react';

import type { SharedProps } from '../../types';
import { Icon, type IconName } from '../icons';
import { Logo, agentLogos } from '../logos';
import { useChoice } from '../projects/choice';
import type { Subject } from './Panel';
import { type Seen, stoodAt } from './news';
import { type Layout, type PlaceKey, areasOf } from './places';
import { type RoadRun, pace } from './runs';
import { type Hit, Stage } from './stage';

interface Props {
    layout: Layout;
    runs: RoadRun[];
    subject: Subject;
    /** Whether the person picked it, so the road goes there. */
    picked: boolean;
    pointed: Subject | null;
    onPick: (subject: Subject | null) => void;
    onPoint: (subject: Subject | null) => void;
    /** What this person saw last, for the trucks that went on since. */
    seen: Seen | null;
    big: boolean;
    onBig: (big: boolean) => void;
    /** What to show where the browser can't draw the road. */
    instead: ReactNode;
}

const same = (a: Subject | Hit | null, b: Subject | Hit | null) => JSON.stringify(a) === JSON.stringify(b);

/** What a press on `place` shows, for the name beside the pointer. */
const names: Partial<Record<PlaceKey, string>> = {
    sandboxes: 'Sandboxes',
    rules: 'Your rules',
    checks: 'Checks',
    gate: 'Your gate',
    back: 'Turned back',
};

/** The person's runs as trucks on a road: from their projects, past their rules and their gate, to the code host. */
export function LiveRoad(props: Props) {
    const { layout, runs, subject, picked, pointed, onPick, onPoint, seen, big, onBig, instead } = props;
    const { find, mark } = useChoice();
    const { auth } = usePage<SharedProps>().props;
    const box = useRef<HTMLDivElement>(null);
    const logos = useRef<HTMLDivElement>(null);
    const stage = useRef<Stage | null>(null);
    const tags = useRef(new Map<string, HTMLElement>());
    const [failed, setFailed] = useState(false);
    const [dark, setDark] = useState(false);
    /** The runs that found a spot: the others are counted at their place. */
    const [placed, setPlaced] = useState<ReadonlySet<number>>(new Set());
    const garages = useMemo(
        () =>
            layout.garages.map((id) => ({
                id,
                name: find(id)?.name ?? `Project ${id}`,
                color: mark(id)?.color ?? '#4b5678',
            })),
        [layout, find, mark],
    );
    const agents = [...new Set(runs.map((run) => run.agent))].sort();

    useEffect(() => {
        const around = box.current;
        if (!around) return;
        const canvas = document.createElement('canvas');
        canvas.className = 'absolute inset-0 size-full';
        canvas.setAttribute('aria-hidden', 'true');
        around.prepend(canvas);
        const logo = (service: string) => {
            const drawing = logos.current?.querySelector(`[data-logo="${CSS.escape(service)}"] svg`);
            if (!drawing) return null;
            const own = drawing.cloneNode(true) as SVGElement;
            own.setAttribute('width', '256');
            own.setAttribute('height', '256');
            return new XMLSerializer().serializeToString(own);
        };
        const calm = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
        const made = Stage.on(canvas, logo, calm, () => made && hang(made, tags.current));
        if (!made) {
            canvas.remove();
            setFailed(true);
            return;
        }
        stage.current = made;
        // What it looks at first depends on the size, which the observer tells only later.
        made.resize(around.clientWidth, around.clientHeight);
        const sizes = new ResizeObserver(([entry]) => made.resize(entry.contentRect.width, entry.contentRect.height));
        sizes.observe(around);
        // Nothing is drawn for a road nobody sees.
        const sight = new IntersectionObserver(([entry]) => made.show(entry.isIntersecting));
        sight.observe(around);
        const zoom = (event: WheelEvent) => {
            if (!event.ctrlKey && !event.metaKey) return;
            event.preventDefault();
            made.look((camera) => camera.zoomBy(Math.exp(-event.deltaY * 0.004)));
        };
        around.addEventListener('wheel', zoom, { passive: false });
        const lost = (event: Event) => {
            event.preventDefault();
            if (stage.current === made) setFailed(true);
        };
        canvas.addEventListener('webglcontextlost', lost);
        return () => {
            stage.current = null;
            canvas.removeEventListener('webglcontextlost', lost);
            around.removeEventListener('wheel', zoom);
            sizes.disconnect();
            sight.disconnect();
            made.close();
            canvas.remove();
        };
    }, []);

    useEffect(() => {
        const road = stage.current;
        if (!road) return;
        road.update({ layout, garages, runs }, (run) => stoodAt(seen, run, (station) => road.spotsAt(station, run)));
        setPlaced(new Set(road.spots.keys()));
    }, [layout, garages, runs, seen]);

    useEffect(() => {
        const road = stage.current;
        if (!road) return;
        road.picked = 'run' in subject ? subject : isPlace(subject.place) ? { place: subject.place } : null;
        road.hovered = pointed && ('run' in pointed || isPlace(pointed.place)) ? (pointed as Hit) : null;
        road.dark = dark;
        road.wake();
    }, [subject, pointed, dark]);

    // What was picked comes close. Without a pick the whole road is there again.
    useEffect(() => {
        const road = stage.current;
        if (!road) return;
        const phone = road.camera.size.width < 560;
        if (!picked) {
            if (phone) start(road, runs);
            else road.look((camera) => camera.whole());
        } else if ('run' in subject) {
            road.follow(subject.run, phone ? 2.6 : 1.7);
        } else if (subject.place === 'road') {
            road.look((camera) => camera.whole());
        } else if (subject.place !== 'projects') {
            road.visit(subject.place === 'delivered' ? 'host:0' : subject.place, phone ? 2.2 : 1.35);
        }
        // Where the runs are now matters only when something else is picked.
    }, [picked, JSON.stringify(subject)]);

    const held = useRef<{ x: number; y: number; moved: boolean } | null>(null);
    const place = (event: PointerEvent) => {
        const around = box.current!.getBoundingClientRect();
        return [event.clientX - around.left, event.clientY - around.top] as const;
    };
    const press = (event: PointerEvent<HTMLDivElement>) => {
        if (event.button !== 0 || (event.target as HTMLElement).closest('button')) return;
        held.current = { x: event.clientX, y: event.clientY, moved: false };
        event.currentTarget.setPointerCapture(event.pointerId);
    };
    const move = (event: PointerEvent<HTMLDivElement>) => {
        const road = stage.current;
        if (!road) return;
        const from = held.current;
        if (from) {
            const [dx, dy] = [event.clientX - from.x, event.clientY - from.y];
            if (!from.moved && Math.hypot(dx, dy) < 6) return;
            // On a phone the page scrolls up and down, so the road moves only from side to side.
            road.look((camera) => camera.drag(dx, event.pointerType === 'mouse' ? dy : 0));
            held.current = { x: event.clientX, y: event.clientY, moved: true };
        } else if (event.pointerType === 'mouse' && !(event.target as HTMLElement).closest('button')) {
            const hit = road.under(...place(event));
            if (!same(hit, pointed)) onPoint(hit);
        }
    };
    const drop = (event: PointerEvent<HTMLDivElement>) => {
        const from = held.current;
        held.current = null;
        if (!from || from.moved || event.type !== 'pointerup') return;
        const hit = stage.current?.under(...place(event));
        if (hit) onPick(hit);
    };

    if (failed) return <>{instead}</>;

    const now = Date.now();
    const more = overflow(runs, placed, layout);
    const aimed = pointed && 'place' in pointed && isPlace(pointed.place) ? pointed.place : null;
    const areas = new Map(areasOf(layout).map((area) => [area.key, area]));
    const register = (key: string) => (tag: HTMLElement | null) => {
        if (tag) tags.current.set(key, tag);
        else tags.current.delete(key);
    };
    return (
        <div
            ref={box}
            role="group"
            aria-label={
                runs.length === 0
                    ? 'The road, with no run on it now'
                    : `The road: ${runs.map((run) => `${run.title}, ${run.says}`).join('; ')}`
            }
            onPointerDown={press}
            onPointerMove={move}
            onPointerUp={drop}
            onPointerCancel={drop}
            onPointerLeave={() => pointed && onPoint(null)}
            className={`relative isolate min-h-0 w-full touch-pan-y overflow-hidden select-none ${aimed || (pointed && 'run' in pointed) ? 'cursor-pointer' : 'cursor-grab active:cursor-grabbing'} ${
                big ? 'h-full' : 'h-80 @3xl:h-[27.5rem]'
            } ${dark ? 'bg-[#313c5f]' : 'bg-paper'}`}
        >
            <div ref={logos} hidden>
                {agents.map((agent) => (
                    <span key={agent} data-logo={agent}>
                        {agentLogos[agent] ? (
                            <Logo service={agentLogos[agent]} name="" bare />
                        ) : (
                            <Icon name="terminal" />
                        )}
                    </span>
                ))}
                {layout.hosts.map((host) => (
                    <span key={host} data-logo={host}>
                        {host === 'local' ? <Icon name="folder" /> : <Logo service={host} name="" bare />}
                    </span>
                ))}
            </div>
            {runs
                .filter((run) => placed.has(run.id))
                .map((run) => {
                    const on = 'run' in subject && subject.run === run.id;
                    const near = on || (pointed !== null && 'run' in pointed && pointed.run === run.id);
                    const slow = !run.yours && run.station !== 'back' && run.station !== 'host' && pace(run, now).slow;
                    return (
                        <button
                            key={run.id}
                            ref={register(`run:${run.id}`)}
                            type="button"
                            data-first={run.yours || near ? '' : undefined}
                            onClick={() => onPick({ run: run.id })}
                            onPointerEnter={() => onPoint({ run: run.id })}
                            onPointerLeave={() => onPoint(null)}
                            aria-label={`${run.title}: ${run.says}`}
                            className={`absolute top-0 left-0 flex ${slow ? 'max-w-64' : 'max-w-52'} items-center gap-1.5 rounded-full border px-2 py-0.5 text-xs font-medium whitespace-nowrap shadow-sm will-change-transform ${
                                run.yours
                                    ? 'border-amber bg-amber text-ink'
                                    : run.station === 'back'
                                      ? 'border-stop/40 bg-white text-stop'
                                      : 'border-rule bg-white text-ink'
                            } ${on ? 'ring-2 ring-sign' : ''} ${near ? 'z-20' : 'z-10'}`}
                        >
                            {(slow || run.station === 'back') && (
                                <Icon name={slow ? 'clock' : 'stop'} className="size-3 shrink-0" />
                            )}
                            <span className="truncate">
                                {near ? (
                                    run.title
                                ) : big || run.yours ? (
                                    <>
                                        <span className="@max-3xl:hidden">{run.title}</span>
                                        <span className="@3xl:hidden">#{run.id}</span>
                                    </>
                                ) : (
                                    `#${run.id}`
                                )}
                            </span>
                            {slow && !near && <span className="shrink-0 text-muted">slow</span>}
                        </button>
                    );
                })}
            {more.map(({ key, count }) => (
                <button
                    key={key}
                    ref={register(`more:${key}`)}
                    type="button"
                    data-at={areas.get(key)!.label.join()}
                    onClick={() => onPick({ place: key })}
                    className="absolute top-0 left-0 z-10 rounded-full border border-sign bg-sign px-2 py-0.5 text-xs font-medium whitespace-nowrap text-white shadow-sm"
                >
                    +{count} more
                </button>
            ))}
            {aimed && (
                <span
                    ref={register(`place:${aimed}`)}
                    data-at={areas.get(aimed)!.label.join()}
                    className="pointer-events-none absolute top-0 left-0 z-20 rounded-lg bg-ink px-2 py-1 text-xs font-medium whitespace-nowrap text-white shadow"
                >
                    {names[aimed] ?? garages.find(({ id }) => aimed === `project:${id}`)?.name ?? 'What went out'}
                </span>
            )}
            {layout.otherProjects > 0 && (
                <button
                    type="button"
                    onClick={() => onPick({ place: 'projects' })}
                    className="absolute bottom-3 left-3 z-10 rounded-lg border border-rule bg-white/95 px-2.5 py-1.5 text-xs font-medium shadow-sm hover:border-sign hover:text-sign"
                >
                    {layout.otherProjects === 1 ? '1 more project' : `${layout.otherProjects} more projects`}
                </button>
            )}
            <div
                role="group"
                aria-label="The view"
                className="absolute top-3 right-3 z-10 flex rounded-lg border border-rule bg-white/95 p-0.5 shadow-sm"
            >
                {(
                    [
                        ['Closer', 'plus', (road) => road.look((camera) => camera.zoomBy(1.35))],
                        ['Further away', 'minus', (road) => road.look((camera) => camera.zoomBy(1 / 1.35))],
                        ['Turn left', 'turnLeft', (road) => road.look((camera) => camera.turnBy(-0.3))],
                        ['Turn right', 'turnRight', (road) => road.look((camera) => camera.turnBy(0.3))],
                        ['The whole road', 'whole', (road) => road.look((camera) => camera.whole())],
                    ] as [string, IconName, (road: Stage) => void][]
                ).map(([label, icon, act]) => (
                    <Control
                        key={label}
                        label={label}
                        icon={icon}
                        onClick={() => stage.current && act(stage.current)}
                        wide={icon.startsWith('turn')}
                    />
                ))}
                <Control
                    label={dark ? 'Make it day' : 'Make it night'}
                    icon="moon"
                    on={dark}
                    onClick={() => setDark(!dark)}
                    wide
                />
                <Control
                    label={big ? 'Back to the page' : 'Fill the window'}
                    icon={big ? 'minimize' : 'maximize'}
                    onClick={() => onBig(!big)}
                />
            </div>
            {runs.length === 0 && (
                <p className="pointer-events-none absolute inset-x-0 bottom-4 mx-auto w-fit max-w-[90%] rounded-full bg-ink/85 px-4 py-1.5 text-center text-xs font-medium text-white">
                    {auth.user ? 'Press a garage to send an agent out from there' : 'No run is on the road'}
                </p>
            )}
        </div>
    );
}

function Control({
    label,
    icon,
    onClick,
    on,
    wide = false,
}: {
    label: string;
    icon: IconName;
    onClick: () => void;
    on?: boolean;
    /** Whether it is left out where there is little room. */
    wide?: boolean;
}) {
    return (
        <button
            type="button"
            onClick={onClick}
            aria-label={label}
            aria-pressed={on}
            title={label}
            className={`size-9 items-center justify-center rounded-md hover:bg-paper hover:text-sign ${on ? 'bg-tint text-sign' : 'text-muted'} ${wide ? 'hidden sm:flex' : 'flex'}`}
        >
            <Icon name={icon} />
        </button>
    );
}

const isPlace = (place: PlaceKey | 'road' | 'delivered'): place is PlaceKey =>
    place !== 'road' && place !== 'delivered' && place !== 'projects';

/** On a phone only a part of the road fits, so it starts where the person is needed, or where the work is. */
function start(road: Stage, runs: RoadRun[]) {
    const waits = runs.some((run) => run.yours && run.station === 'gate');
    road.visit(waits ? 'gate' : 'sandboxes', waits ? 2.4 : 1.7);
}

/** How many runs there was no room for, at each place. */
function overflow(runs: RoadRun[], placed: ReadonlySet<number>, layout: Layout): { key: PlaceKey; count: number }[] {
    const counts = new Map<PlaceKey, number>();
    for (const run of runs) {
        if (placed.has(run.id)) continue;
        const key = placeOf(run, layout);
        if (key) counts.set(key, (counts.get(key) ?? 0) + 1);
    }
    return [...counts].map(([key, count]) => ({ key, count }));
}

function placeOf(run: RoadRun, layout: Layout): PlaceKey | null {
    switch (run.station) {
        case 'project':
            return layout.garages.includes(run.project) ? `project:${run.project}` : null;
        case 'sandbox':
            return 'sandboxes';
        case 'rules':
        case 'checks':
        case 'gate':
        case 'back':
            return run.station;
        // What went out is counted on the sign, and the building shows the latest.
        case 'bridge':
        case 'host':
            return null;
    }
}

/** Hangs every name over what it names, the most important ones first, so none covers another. */
function hang(stage: Stage, tags: Map<string, HTMLElement>) {
    const { camera, fleet } = stage;
    const taken: { x: number; y: number; half: number; high: number }[] = [];
    const order = [...tags].sort(([, a], [, b]) => Number('first' in b.dataset) - Number('first' in a.dataset));
    for (const [key, tag] of order) {
        const [kind, id] = key.split(':');
        const truck = kind === 'run' ? fleet.trucks.get(Number(id)) : undefined;
        const at = truck ? [truck.x, Stage.NAME, truck.z] : tag.dataset.at?.split(',').map(Number);
        // One still in its garage has no name yet.
        if (!at || (truck && truck.z < -8.8)) {
            tag.style.visibility = 'hidden';
            continue;
        }
        const [px, py] = camera.onScreen(at[0], at[1], at[2]);
        const [half, high] = [tag.offsetWidth / 2 + 2, tag.offsetHeight + 3];
        const { width, height } = camera.size;
        if (px < 0 || px > width || py < 0 || py > height + high) {
            tag.style.visibility = 'hidden';
            continue;
        }
        const x = Math.max(half + 2, Math.min(width - half - 2, px));
        let y = Math.max(high, py);
        for (let tries = 0; tries < 6; tries++) {
            const hit = taken.find((one) => Math.abs(one.x - x) < one.half + half && Math.abs(one.y - y) < high);
            if (!hit) break;
            y = hit.y - high;
        }
        // Far from its truck a name says nothing. The truck itself can still be pressed.
        if (!('first' in tag.dataset) && py - y > 2.2 * high) {
            tag.style.visibility = 'hidden';
            continue;
        }
        taken.push({ x, y, half, high });
        tag.style.visibility = '';
        tag.style.transform = `translate(${x.toFixed(1)}px, ${y.toFixed(1)}px) translate(-50%, -100%)`;
    }
}
