import { usePage } from '@inertiajs/react';
import { type ReactNode, useEffect, useMemo, useState } from 'react';

import type { SharedProps } from '../../types';
import { Icon } from '../icons';
import { useChoice } from '../projects/choice';
import type { Subject } from './Panel';
import { RoadBox, useRoad } from './RoadBox';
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
    const road = useRoad((paper) => new Stage(paper));
    const { stage, hang } = road;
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

    useEffect(() => {
        const now = stage.current;
        if (!now) return;
        now.update({ layout, garages, runs }, (run) => stoodAt(seen, run, (station) => now.spotsAt(station, run)));
        setPlaced(new Set(now.spots.keys()));
    }, [layout, garages, runs, seen, stage]);

    useEffect(() => {
        const now = stage.current;
        if (!now) return;
        now.picked = 'run' in subject ? subject : isPlace(subject.place) ? { place: subject.place } : null;
        now.hovered = pointed && ('run' in pointed || isPlace(pointed.place)) ? (pointed as Hit) : null;
        now.wake();
    }, [subject, pointed, stage]);

    // What was picked comes close. Without a pick the whole road is there again.
    useEffect(() => {
        const now = stage.current;
        if (!now) return;
        const phone = now.camera.size.width < 560;
        if (!picked) {
            if (phone) start(now, runs);
            else now.look((camera) => camera.whole());
        } else if ('run' in subject) {
            now.follow(subject.run, phone ? 2.6 : 1.7);
        } else if (subject.place === 'road') {
            now.look((camera) => camera.whole());
        } else if (subject.place !== 'projects') {
            now.visit(subject.place === 'delivered' ? 'host:0' : subject.place, phone ? 2.2 : 1.35);
        }
        // Where the runs are now matters only when something else is picked.
    }, [picked, JSON.stringify(subject)]);

    // A flat map needs no window of its own.
    useEffect(() => {
        if (road.failed) onBig(false);
    }, [road.failed]);
    if (road.failed) return <>{instead}</>;

    const now = Date.now();
    const more = overflow(runs, placed, layout);
    const aimed = pointed && 'place' in pointed && isPlace(pointed.place) ? pointed.place : null;
    const areas = new Map(areasOf(layout).map((area) => [area.key, area]));
    return (
        <RoadBox
            road={road}
            label={
                runs.length === 0
                    ? 'The road, with no run on it now'
                    : `The road: ${runs.map((run) => `${run.title}, ${run.says}`).join('; ')}`
            }
            size="h-80 @3xl:h-[27.5rem]"
            agents={[...new Set(runs.map((run) => run.agent))].sort()}
            hosts={layout.hosts}
            pointing={aimed !== null || (pointed !== null && 'run' in pointed)}
            onPress={(x, y) => {
                const hit = stage.current?.under(x, y);
                if (hit) onPick(hit);
            }}
            onPoint={(at) => {
                const hit = at && (stage.current?.under(...at) ?? null);
                if (!same(hit, pointed)) onPoint(hit);
            }}
            big={big}
            onBig={onBig}
        >
            {runs
                .filter((run) => placed.has(run.id))
                .map((run) => {
                    const on = 'run' in subject && subject.run === run.id;
                    const near = on || (pointed !== null && 'run' in pointed && pointed.run === run.id);
                    const slow = !run.yours && run.station !== 'back' && run.station !== 'host' && pace(run, now).slow;
                    return (
                        <button
                            key={run.id}
                            ref={hang(`truck:${run.id}`)}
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
                    ref={hang(`more:${key}`)}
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
                    ref={hang(`place:${aimed}`)}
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
            {runs.length === 0 && (
                <p className="pointer-events-none absolute inset-x-0 bottom-4 mx-auto w-fit max-w-[90%] rounded-full bg-ink/85 px-4 py-1.5 text-center text-xs font-medium text-white">
                    {auth.user ? 'Press a garage to send an agent out from there' : 'No run is on the road'}
                </p>
            )}
        </RoadBox>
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
