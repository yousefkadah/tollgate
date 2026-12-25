import { usePage } from '@inertiajs/react';
import { useEffect, useMemo, useRef, useState } from 'react';

import type { RunStep, SharedProps } from '../../types';
import { Icon, type IconName } from '../icons';
import { AgentsMap } from '../map/AgentsMap';
import { SystemMap } from '../map/SystemMap';
import type { SystemMapData } from '../map/system';
import { useChoice } from '../projects/choice';
import type { Waiting } from '../waiting';
import { LiveRoad } from './LiveRoad';
import { Panel, Since, type Subject } from './Panel';
import { type News, type Seen, newsSince, readSeen, seenNow } from './news';
import { type Layout, layoutOf } from './places';
import { type DeliveredRun, runsOf } from './runs';

interface Props {
    map: SystemMapData;
    waiting: { for_you: Waiting[]; for_others: number; more: number[] };
    counts: Record<'in_progress' | 'awaiting_approval' | 'done_this_week' | 'stopped_this_week', number>;
    running: { id: number; steps: RunStep[] }[];
    delivered: DeliveredRun[];
    /** What the person's plan has left for agents, in a few words. */
    plan: string | null;
    canStart: boolean;
    picked: Subject | null;
    onPick: (subject: Subject | null) => void;
}

const KEPT = 'tollgate.road';

/** The live road, with what is picked on it beside it, or a picture of the whole system. */
export function RoadCard(props: Props) {
    const { map, waiting, counts, running, delivered, plan, canStart, picked, onPick } = props;
    const { auth } = usePage<SharedProps>().props;
    const { projects, project, id: chosen } = useChoice();
    const [view, setView] = useState<'road' | 'system'>('road');
    const [big, setBig] = useState(false);
    const [pointed, setPointed] = useState<Subject | null>(null);
    const runs = useMemo(() => runsOf(map, delivered, waiting.for_you), [map, delivered, waiting.for_you]);
    const layout = useSteady(layoutOf(project ? [project.id] : projects.map(({ id }) => id), map.hosts, runs));
    const { seen, news, letGo } = useNews(`${KEPT}.${auth.user?.id}.${chosen ?? 'all'}`, runs);
    const steps = useMemo(() => new Map(running.map((run) => [run.id, run.steps])), [running]);

    useEffect(() => {
        if (!big) return;
        const out = (event: KeyboardEvent) => event.key === 'Escape' && setBig(false);
        const { overflow } = document.body.style;
        document.body.style.overflow = 'hidden';
        window.addEventListener('keydown', out);
        return () => {
            document.body.style.overflow = overflow;
            window.removeEventListener('keydown', out);
        };
    }, [big]);

    // What needs the person comes first, and else what is under way.
    const subject: Subject = picked ?? { place: waiting.for_you.length > 0 ? 'gate' : 'road' };
    const pick = (next: Subject | null) => {
        setView('road');
        setPointed(null);
        onPick(next);
    };
    const panel = {
        subject,
        picked: picked !== null,
        runs,
        layout,
        waiting,
        steps,
        canStart,
        plan,
        onPick: pick,
        onPoint: setPointed,
    };
    return (
        <section
            id="road"
            aria-label="Live road"
            className={`@container flex flex-col overflow-hidden bg-white ${
                big ? 'fixed inset-0 z-50' : 'mb-6 scroll-mt-20 rounded-2xl border border-rule shadow-sm'
            }`}
        >
            <header className="flex flex-wrap items-center gap-x-6 gap-y-3 p-3 sm:p-4">
                <Sign waiting={waiting} counts={counts} subject={subject} onPick={pick} />
                {!big && (
                    <div
                        className="flex rounded-lg border border-rule p-1 text-sm"
                        role="group"
                        aria-label="What the picture shows"
                    >
                        {(
                            [
                                ['road', 'Live road'],
                                ['system', 'How it works'],
                            ] as const
                        ).map(([key, label]) => (
                            <button
                                key={key}
                                type="button"
                                aria-pressed={view === key}
                                onClick={() => setView(key)}
                                className={`rounded-md px-3 py-1.5 ${view === key ? 'bg-sign text-white' : 'text-muted hover:bg-paper hover:text-ink'}`}
                            >
                                {label}
                            </button>
                        ))}
                    </div>
                )}
            </header>
            {view === 'system' && !big ? (
                <SystemMap map={map} waiting={waiting.for_you} />
            ) : (
                <div
                    className={`grid border-t border-rule @3xl:grid-cols-[minmax(0,1fr)_20.5rem] ${big ? 'min-h-0 flex-1 grid-rows-[minmax(0,1fr)_minmax(0,1fr)] @3xl:grid-rows-1' : ''}`}
                >
                    {seen === undefined ? (
                        <div className="h-80 bg-paper @3xl:h-[27.5rem]" />
                    ) : (
                        <LiveRoad
                            layout={layout}
                            runs={runs}
                            subject={subject}
                            picked={picked !== null}
                            pointed={pointed}
                            onPick={pick}
                            onPoint={setPointed}
                            seen={seen}
                            big={big}
                            onBig={setBig}
                            instead={<AgentsMap map={map} waiting={waiting.for_you} />}
                        />
                    )}
                    <div
                        className={`flex min-h-0 flex-col overflow-y-auto border-rule @max-3xl:border-t @3xl:border-l ${big ? '' : '@3xl:h-[27.5rem]'}`}
                    >
                        {seen && <Since news={news} at={seen.at} onPick={pick} onSeen={letGo} />}
                        <Panel {...panel} />
                    </div>
                </div>
            )}
        </section>
    );
}

/** The same layout as long as nothing in it changed, so the land isn't built again. */
function useSteady(layout: Layout): Layout {
    const kept = useRef(layout);
    if (JSON.stringify(kept.current) !== JSON.stringify(layout)) kept.current = layout;
    return kept.current;
}

/** The figures over the road. Each one shows its runs. */
function Sign({
    waiting,
    counts,
    subject,
    onPick,
}: Pick<Props, 'waiting' | 'counts' | 'onPick'> & { subject: Subject }) {
    const figures: { place: 'gate' | 'road' | 'delivered' | 'back'; icon: IconName; says: string; count: string }[] = [
        {
            place: 'gate',
            icon: 'waiting',
            says: 'For you',
            count: `${waiting.for_you.length}${waiting.more.length > 0 ? '+' : ''}`,
        },
        { place: 'road', icon: 'progress', says: 'On the road', count: String(counts.in_progress) },
        { place: 'delivered', icon: 'check', says: 'Done this week', count: String(counts.done_this_week) },
        { place: 'back', icon: 'stop', says: 'Turned back', count: String(counts.stopped_this_week) },
    ];
    return (
        <ul
            aria-label="This week on the road"
            className="grid min-w-0 flex-1 basis-80 grid-cols-4 rounded-xl bg-sign p-1 text-white outline-2 -outline-offset-4 outline-white/90"
        >
            {figures.map(({ place, icon, says, count }) => {
                const on = 'place' in subject && subject.place === place;
                return (
                    <li key={place} className="min-w-0">
                        <button
                            type="button"
                            aria-pressed={on}
                            onClick={() => onPick({ place })}
                            className={`flex w-full flex-col items-center gap-x-2.5 rounded-lg px-1 py-2 sm:flex-row sm:justify-center sm:px-3 ${on ? 'bg-white/20' : 'hover:bg-white/10'}`}
                        >
                            <span
                                className={`flex items-center gap-1.5 text-2xl font-semibold tabular-nums ${place === 'gate' && count !== '0' ? 'text-amber' : ''}`}
                            >
                                <Icon name={icon} className="size-4.5" />
                                {count}
                            </span>
                            <span className="truncate text-xs sm:text-sm">{says}</span>
                        </button>
                    </li>
                );
            })}
        </ul>
    );
}

/**
 * What happened since this person last saw the road, kept in their browser under `key`. `seen` is
 * `undefined` until that was read. What changes while they look is no news.
 */
function useNews(key: string, runs: ReturnType<typeof runsOf>) {
    const [seen, setSeen] = useState<Seen | null | undefined>(undefined);
    const [news, setNews] = useState<News[]>([]);
    const last = useRef<Seen | null>(null);
    const keep = () => {
        last.current = seenNow(runs, Date.now());
        try {
            localStorage.setItem(key, JSON.stringify(last.current));
        } catch {
            // Without it, nothing counts as new.
        }
    };
    useEffect(() => {
        let kept: string | null = null;
        try {
            kept = localStorage.getItem(key);
        } catch {
            // A browser that keeps nothing.
        }
        const before = readSeen(kept);
        setSeen(before);
        setNews(newsSince(before, runs));
        keep();
        // Read once for each list of runs there is to look at.
    }, [key]);
    useEffect(() => {
        if (seen === undefined) return;
        if (document.visibilityState === 'visible') {
            keep();
            return;
        }
        // It changed behind another tab, so it is news once they are back.
        const away = newsSince(last.current, runs);
        if (away.length === 0) return;
        setSeen(last.current);
        setNews((known) => [...away, ...known.filter(({ run }) => !away.some((one) => one.run.id === run.id))]);
    }, [runs]);
    return { seen, news, letGo: () => setNews([]) };
}
