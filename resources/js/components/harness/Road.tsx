import { type ReactNode, useEffect, useState } from 'react';

import { Icon } from '../icons';
import { LogoMark, agentLogos } from '../logos';
import { MapButton } from '../map/RunMap';
import { useStill } from '../map/drawing';
import { Details } from './Details';
import { given, limitOf, onASign, says, stations, warns, ways } from './story';
import type { Files, Harness, Way } from './types';

/** How long the truck stands at each station. */
const STOP_MS = 3800;

/** How long it takes to the next one. */
const ARRIVES_MS = 1000;

/** Where a station stands along the road, in percent of its length. */
const along = (index: number) => ((index + 0.5) / stations.length) * 100;

/** The road an agent takes through a project: press a sign to see what waits there, or send one along. */
export function Road({ harness, files }: { harness: Harness; files: Files | undefined }) {
    const still = useStill();
    const [chosen, setChosen] = useState(harness.usual);
    const [at, setAt] = useState(0);
    const [riding, setRiding] = useState(false);
    const way = harness.ways.find((one) => one.key === chosen) ?? harness.ways[0];
    const last = at === stations.length - 1;
    useEffect(() => {
        if (!riding) return;
        const timer = setTimeout(() => (last ? setRiding(false) : setAt(at + 1)), last ? ARRIVES_MS : STOP_MS);
        return () => clearTimeout(timer);
    }, [riding, at, last]);
    if (!way) return null;

    const read = files ? given(files, way) : [];
    const over = read.some((file) => file.over);
    // What is too long to be handed over isn't on the truck.
    const loaded = way.reads === 'handed' ? read.filter((file) => !file.over) : read;
    const limit = files ? limitOf(files, way) : null;
    const station = stations[at];
    const go = (index: number) => {
        setRiding(false);
        setAt(index);
    };

    return (
        <section
            aria-label={`An agent’s way through ${harness.project.name}`}
            className="@container mb-8 overflow-hidden rounded-2xl border border-rule bg-white shadow-sm"
        >
            <WaysToStart ways={harness.ways} chosen={way} onChoose={(key) => setChosen(key)} />
            <div className="relative bg-tint pt-5">
                <ol className="grid grid-cols-5">
                    {stations.map(({ key, icon, title }, index) => (
                        <li key={key} className="relative flex flex-col items-center">
                            <button
                                type="button"
                                aria-current={index === at ? 'step' : undefined}
                                onClick={() => go(index)}
                                className={`relative z-10 flex w-[calc(100%-0.5rem)] max-w-36 flex-col items-center gap-1 rounded-lg border-2 border-white px-1 py-2 text-xs font-semibold text-white shadow-sm @2xl:flex-row @2xl:justify-center @2xl:gap-2 @2xl:py-3 @2xl:text-base ${
                                    index === at ? 'bg-ink' : 'bg-sign hover:bg-sign-deep'
                                }`}
                            >
                                <Icon name={icon} className="size-4 @2xl:size-5" />
                                {title}
                                {warns(key, harness, files, way) && (
                                    <span className="absolute -top-2.5 -right-1 flex size-6 items-center justify-center rounded-full border-2 border-white bg-amber text-ink">
                                        <Icon name="warning" className="size-3.5" />
                                        <span className="sr-only">: needs a look</span>
                                    </span>
                                )}
                            </button>
                            <span aria-hidden="true" className="h-20 w-1.5 bg-muted/50 @2xl:h-24" />
                        </li>
                    ))}
                </ol>
                <div aria-hidden="true" className="relative h-9 bg-ink">
                    <span className="absolute inset-x-0 top-1/2 border-t-2 border-dashed border-white/45" />
                </div>
                {over && limit !== null && <LoadLimit limit={limit} />}
                <span
                    aria-hidden="true"
                    style={{ left: `${along(at)}%` }}
                    className={`absolute bottom-3.5 z-10 -translate-x-1/2 ${still ? '' : 'transition-[left] duration-1000 ease-in-out'}`}
                >
                    <Truck files={loaded.length} over={loaded.some((file) => file.over)} moving={riding && !still} />
                </span>
            </div>
            <div className="p-4 sm:p-6">
                <div className="flex flex-wrap items-start justify-between gap-x-6 gap-y-3">
                    <div className="min-w-0 flex-1 basis-72" role="status">
                        <h2 className="text-sm font-medium text-muted">{station.title}</h2>
                        <p className="mt-0.5 text-lg font-semibold text-balance">
                            {says(station.key, harness, files, way)}
                        </p>
                    </div>
                    {riding ? (
                        <MapButton onClick={() => setRiding(false)}>Pause</MapButton>
                    ) : (
                        <MapButton
                            icon="arrow"
                            onClick={() => {
                                if (last) setAt(0);
                                setRiding(true);
                            }}
                        >
                            {at === 0 || last ? 'Send an agent along' : 'Drive on'}
                        </MapButton>
                    )}
                </div>
                <Details station={station.key} harness={harness} files={files} way={way} />
            </div>
        </section>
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
    return (
        <div
            role="group"
            aria-label="How the agent starts"
            className="flex items-center gap-2 overflow-x-auto border-b border-rule p-3 sm:px-6"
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

/** The sign a real road has where a truck may be too heavy for it. */
function LoadLimit({ limit }: { limit: number }) {
    return (
        <span
            aria-hidden="true"
            style={{ left: `${(along(0) + along(1)) / 2}%` }}
            className="absolute bottom-9 flex -translate-x-1/2 flex-col items-center"
        >
            <span className="flex size-10 items-center justify-center rounded-full border-4 border-stop bg-white text-[11px] font-bold tabular-nums @2xl:size-12 @2xl:text-sm">
                {onASign(limit)}
            </span>
            <span className="h-3 w-1 bg-muted @2xl:h-5" />
        </span>
    );
}

/** An agent on its way, with your task and what it was given to read on its back. */
function Truck({ files, over, moving }: { files: number; over: boolean; moving: boolean }) {
    // The task is the first box. More than a handful looks the same.
    const boxes = Math.min(files, 5);
    return (
        <svg viewBox="0 0 104 76" className="h-11 w-15 @2xl:h-19 @2xl:w-26">
            <Box x={5} y={35} width={16} height={16} className="fill-good" />
            {over ? (
                <>
                    <Box x={22} y={2} width={40} height={49} className="fill-amber" />
                    <path d="M28 12h28M28 20h28M28 28h28M28 36h20" className="stroke-ink/60" strokeWidth={2.5} />
                </>
            ) : (
                Array.from({ length: boxes }, (_, index) => (
                    <Box
                        key={index}
                        x={22 + (index % 3) * 14}
                        y={index < 3 ? 38 : 25}
                        width={13}
                        height={13}
                        className="fill-white"
                    />
                ))
            )}
            <path d="M3 51h62v9H3z" className="fill-sign-deep stroke-ink" strokeWidth={2} />
            <path
                d="M66 60V30a3 3 0 0 1 3-3h16a4 4 0 0 1 3.4 1.9L98 43a5 5 0 0 1 .8 2.7V57a3 3 0 0 1-3 3z"
                className="fill-sign stroke-ink"
                strokeWidth={2}
                strokeLinejoin="round"
            />
            <path d="M73 33h10.5l6.5 10H73z" className="fill-white" />
            <Wheel x={18} moving={moving} />
            <Wheel x={50} moving={moving} />
            <Wheel x={84} moving={moving} />
        </svg>
    );
}

function Box({
    className,
    ...at
}: {
    x: number;
    y: number;
    width: number;
    height: number;
    className: string;
}): ReactNode {
    return <rect {...at} rx={1.5} className={`stroke-ink ${className}`} strokeWidth={2} />;
}

function Wheel({ x, moving }: { x: number; moving: boolean }) {
    return (
        <g transform={`translate(${x} 63)`}>
            <g className={moving ? 'animate-spin' : ''}>
                <circle r={8.5} className="fill-ink stroke-white" strokeWidth={2.5} />
                <path d="M-3.5 0h7M0-3.5v7" className="stroke-white" strokeWidth={2} />
            </g>
        </g>
    );
}
