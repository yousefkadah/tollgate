import { useEffect, useRef, useState } from 'react';

import { Icon } from '../icons';
import { LogoMark, agentLogos } from '../logos';
import { MapButton } from '../map/RunMap';
import { FlatRoadway, FlatTruck } from '../road/FlatTruck';
import { Answer } from './Answer';
import { type Fix, says, stops, toFix, verdict, ways } from './story';
import type { Files, Harness, Way } from './types';

/** How long the truck stands at each stop. */
const STOP_MS = 3200;

/** How long it takes to the next one. */
const ARRIVES_MS = 1000;

/** Where a stop is along the road, in percent of its length. */
const along = (index: number) => ((index + 0.5) / stops.length) * 100;

/**
 * What an agent gets on a project: a road with one question at each stop, answered in a sentence.
 * It starts where something is to be fixed.
 */
export function Road({ harness, files }: { harness: Harness; files: Files | undefined }) {
    const [chosen, setChosen] = useState(harness.usual);
    const [went, setWent] = useState<number | null>(null);
    const [riding, setRiding] = useState(false);
    const way = harness.ways.find((one) => one.key === chosen) ?? harness.ways[0];
    const fixes = way ? toFix(harness, files, way) : [];
    const first = stops.findIndex(({ key }) => key === fixes[0]?.stop);
    const at = went ?? Math.max(0, first);
    const last = at === stops.length - 1;
    useEffect(() => {
        if (!riding) return;
        const timer = setTimeout(() => (last ? setRiding(false) : setWent(at + 1)), last ? ARRIVES_MS : STOP_MS);
        return () => clearTimeout(timer);
    }, [riding, at, last]);
    if (!way) return null;

    const stop = stops[at];
    const asks = (key: string) => fixes.some((fix) => fix.stop === key);
    const go = (index: number) => {
        setRiding(false);
        setWent(index);
    };

    return (
        <section aria-labelledby="gets" className="mb-10">
            <div className="mb-4 flex flex-wrap items-center justify-between gap-x-6 gap-y-3">
                <div className="min-w-0">
                    <h1 id="gets" className="text-2xl font-semibold text-balance break-words">
                        What an agent gets on {harness.project.name}
                    </h1>
                    {harness.ways.length === 1 && (
                        <p className="mt-1 text-sm text-muted">
                            {ways[way.key].name} {ways[way.key].from}
                        </p>
                    )}
                </div>
                <Verdict {...verdict(harness, files, way)} />
            </div>
            {harness.ways.length > 1 && (
                <WaysToStart ways={harness.ways} chosen={way} onChoose={(key) => setChosen(key)} />
            )}
            <div className="@container overflow-hidden rounded-2xl border border-rule bg-white shadow-sm">
                <ol className="grid grid-cols-4 px-2 pt-6 sm:px-4">
                    {stops.map(({ key, icon, asks: question }, index) => (
                        <li key={key} className="flex justify-center">
                            <button
                                type="button"
                                aria-current={index === at ? 'step' : undefined}
                                onClick={() => go(index)}
                                className="group flex w-full max-w-48 flex-col items-center gap-2 rounded-lg px-1 pb-2 text-center text-xs leading-tight font-medium text-balance @xl:text-base"
                            >
                                <span
                                    className={`relative flex size-11 items-center justify-center rounded-full border-2 transition-colors @xl:size-14 ${
                                        index === at
                                            ? 'border-sign bg-sign text-white'
                                            : 'border-rule bg-white text-sign group-hover:border-sign'
                                    }`}
                                >
                                    <Icon name={icon} className="size-5 @xl:size-6" />
                                    {(files !== undefined || key !== 'read') && (
                                        <Mark asks={asks(key) || (key === 'read' && !!files?.problem)} />
                                    )}
                                </span>
                                {question}
                            </button>
                        </li>
                    ))}
                </ol>
                <div aria-hidden="true" className="relative mt-1 h-19 @xl:h-24">
                    <FlatRoadway className="h-7 @xl:h-9" />
                    <span
                        style={{ left: `clamp(50px, ${along(at)}%, 100% - 50px)` }}
                        className="absolute bottom-3 -translate-x-1/2 motion-safe:transition-[left] motion-safe:duration-1000 motion-safe:ease-in-out @xl:bottom-4"
                    >
                        <FlatTruck moving={riding} className="h-11 w-24 @xl:h-15 @xl:w-32">
                            {stops.slice(0, at + 1).map(({ key }, index) => boxes(asks(key), index))}
                        </FlatTruck>
                    </span>
                </div>
                <div className="p-4 sm:p-6">
                    <div className="flex flex-wrap items-start justify-between gap-x-6 gap-y-3">
                        <p role="status" className="min-w-0 flex-1 basis-72 text-xl font-semibold text-balance">
                            {says(stop.key, harness, files, way)}
                        </p>
                        {riding ? (
                            <MapButton icon="pause" onClick={() => setRiding(false)}>
                                Pause
                            </MapButton>
                        ) : (
                            <MapButton
                                icon="arrow"
                                onClick={() => {
                                    if (last || went === null) setWent(0);
                                    setRiding(true);
                                }}
                            >
                                Drive through
                            </MapButton>
                        )}
                    </div>
                    <Answer
                        key={stop.key}
                        stop={stop.key}
                        fixes={fixes.filter((fix: Fix) => fix.stop === stop.key)}
                        harness={harness}
                        files={files}
                        way={way}
                    />
                </div>
            </div>
        </section>
    );
}

const tones = {
    fine: { look: 'bg-good/20', icon: 'check' },
    fix: { look: 'bg-amber/25', icon: 'warning' },
    looking: { look: 'bg-paper text-muted', icon: 'analyze' },
    unread: { look: 'bg-stop/10 text-stop', icon: 'warning' },
} as const;

/** Whether an agent can go to work here. */
function Verdict({ tone, says: words }: ReturnType<typeof verdict>) {
    const { look, icon } = tones[tone];
    return (
        <p className={`flex shrink-0 items-center gap-2 rounded-full px-4 py-1.5 text-sm font-medium ${look}`}>
            <Icon name={icon} className="size-4" />
            {words}
        </p>
    );
}

/** Whether all is well at a stop. */
function Mark({ asks }: { asks: boolean }) {
    return (
        <span
            className={`absolute -top-1.5 -right-2 flex size-5.5 items-center justify-center rounded-full border-2 border-white text-ink ${asks ? 'bg-amber' : 'bg-good'}`}
        >
            <Icon name={asks ? 'warning' : 'check'} className="size-3" />
            <span className="sr-only">{asks ? 'Needs a look:' : 'Fine:'}</span>
        </span>
    );
}

/** What an agent gets depends on how it is started. */
function WaysToStart({
    ways: offered,
    chosen,
    onChoose,
}: {
    ways: Way[];
    chosen: Way;
    onChoose: (key: Way['key']) => void;
}) {
    const row = useRef<HTMLDivElement>(null);
    // On a phone the one that is usual here can be further along than there is room for.
    useEffect(() => {
        const here = row.current?.querySelector<HTMLElement>('[aria-pressed="true"]');
        if (here) row.current!.scrollLeft = here.offsetLeft - row.current!.offsetLeft;
    }, []);
    return (
        <div
            ref={row}
            role="group"
            aria-label="How the agent starts"
            className="mb-4 flex items-stretch gap-2 overflow-x-auto pb-1 sm:flex-wrap sm:overflow-visible"
        >
            {offered.map((way) => {
                const { name, from, agent } = ways[way.key];
                const here = way.key === chosen.key;
                return (
                    <button
                        key={way.key}
                        type="button"
                        aria-pressed={here}
                        onClick={() => onChoose(way.key)}
                        className={`flex min-h-11 shrink-0 items-center gap-2.5 rounded-lg border px-3 text-left text-sm ${
                            here ? 'border-sign bg-tint' : 'border-rule bg-white hover:border-sign'
                        }`}
                    >
                        <span className="flex size-5 shrink-0 items-center justify-center">
                            {agentLogos[agent] ? (
                                <LogoMark service={agentLogos[agent]} />
                            ) : (
                                <Icon name="terminal" className="size-5 text-sign" />
                            )}
                        </span>
                        <span>
                            <span className="block font-medium">{name}</span>
                            <span className="block text-xs text-muted">{from}</span>
                        </span>
                    </button>
                );
            })}
        </div>
    );
}

/** What the agent carries: a box from each stop, amber where something is to be fixed. */
const boxes = (asks: boolean, index: number) => (
    <rect
        key={index}
        x={5 + index * 14.5}
        y={9}
        width={13}
        height={13}
        rx={1.5}
        className={`stroke-ink ${asks ? 'fill-amber' : 'fill-good'}`}
        strokeWidth={2}
    />
);
