import { useEffect, useState } from 'react';

import { Icon } from '../icons';
import { MapButton } from '../map/RunMap';
import { useStill } from '../map/drawing';
import { type Station, type Tone, type WhatIf, choices, play, standsAt, stations } from './way';

/** How long each moment shows before the next. */
const STEP_MS = 3400;

const circles: Record<Tone | 'passed' | 'idle', string> = {
    idle: 'border-rule bg-white text-sign',
    passed: 'border-sign bg-tint text-sign',
    now: 'border-live bg-sign text-white ring-4 ring-live/30',
    you: 'border-amber bg-amber text-ink ring-4 ring-amber/30',
    bad: 'border-stop bg-stop text-white ring-4 ring-stop/20',
    done: 'border-sign bg-sign text-white ring-4 ring-good',
};

const looks: Record<Tone, string> = {
    now: 'bg-tint ring-sign/20',
    you: 'bg-amber/15 ring-amber/50',
    bad: 'bg-stop/10 ring-stop/30',
    done: 'bg-good/30 ring-good',
};

export interface Count {
    value: number;
    says: string;
    /** Whether it waits for a person. */
    waits?: boolean;
}

/** The way a lesson goes, with how many are at each place now, and what happens to one if things go another way. */
export function Loop({ counts }: { counts: Partial<Record<Station, Count>> }) {
    const still = useStill();
    const [what, setWhat] = useState<WhatIf | null>(null);
    const [step, setStep] = useState(0);
    const [paused, setPaused] = useState(false);
    const moments = what === null ? null : play(what);
    const moment = moments && moments[Math.min(step, moments.length - 1)];
    const last = moments !== null && step >= moments.length - 1;
    useEffect(() => {
        if (what === null || paused || last) return;
        const timer = setTimeout(() => setStep(step + 1), STEP_MS);
        return () => clearTimeout(timer);
    }, [what, step, paused, last]);
    const start = (chosen: WhatIf) => {
        setWhat(chosen);
        setStep(0);
        setPaused(false);
    };

    return (
        <section
            aria-label="How a lesson reaches the next agent"
            className="@container mb-6 overflow-hidden rounded-2xl border border-rule bg-white shadow-sm"
        >
            <ol className="flex flex-col p-5 @3xl:flex-row @3xl:px-4 @3xl:pt-7 @3xl:pb-2">
                {stations.map((station, index) => {
                    const stands = moments ? standsAt(station.key, moments, step) : 'idle';
                    const count = counts[station.key];
                    const here = moment?.at === station.key;
                    const behind = stands !== 'idle';
                    return (
                        <li
                            key={station.key}
                            aria-current={here ? 'step' : undefined}
                            className="relative flex min-w-0 gap-4 pb-6 last:pb-0 @3xl:flex-1 @3xl:flex-col @3xl:items-center @3xl:gap-2.5 @3xl:px-2 @3xl:pb-4 @3xl:text-center"
                        >
                            {index > 0 && (
                                <Way
                                    on={behind && here}
                                    passed={behind}
                                    bad={stands === 'bad'}
                                    className="hidden @3xl:block"
                                />
                            )}
                            {index < stations.length - 1 && (
                                <span
                                    aria-hidden="true"
                                    className="absolute top-13 bottom-1 left-6 w-0.5 bg-rule @3xl:hidden"
                                />
                            )}
                            <span
                                className={`relative z-10 flex size-12 shrink-0 items-center justify-center rounded-full border-2 transition-colors duration-500 @3xl:size-14 ${circles[stands]}`}
                            >
                                <Icon name={station.icon} className="size-5 @3xl:size-6" />
                                {here && (
                                    <span
                                        aria-hidden="true"
                                        className={`absolute -top-2 -right-2 flex size-6 items-center justify-center rounded-md border-2 border-white bg-ink text-white shadow ${
                                            still ? '' : 'animate-bounce'
                                        }`}
                                    >
                                        <Icon name={stands === 'bad' ? 'close' : 'lessons'} className="size-3" />
                                    </span>
                                )}
                            </span>
                            <span className="min-w-0 pt-0.5 @3xl:pt-0">
                                <span className="block text-sm font-semibold">{station.title}</span>
                                <span className="block text-xs text-muted">{station.says}</span>
                                {!moments && count && count.value > 0 && (
                                    <span
                                        className={`mt-1.5 inline-block rounded-full px-2.5 py-0.5 text-xs font-medium tabular-nums ${
                                            count.waits ? 'bg-amber text-ink' : 'bg-tint text-sign'
                                        }`}
                                    >
                                        {count.value} {count.says}
                                    </span>
                                )}
                            </span>
                        </li>
                    );
                })}
            </ol>
            <Back on={last && moment?.at === 'next'} />
            <div className="border-t border-rule bg-paper/50 p-4 sm:px-5">
                {moment && moments && (
                    <>
                        <div className={`rounded-lg p-3 ring-1 ${looks[moment.tone]}`} role="status">
                            <p className="font-medium">{moment.title}</p>
                            <p className="mt-0.5 text-sm">{moment.text}</p>
                        </div>
                        <div className="my-3 flex flex-wrap items-center gap-3">
                            <ol className="flex flex-1 gap-1.5" aria-label="Moments">
                                {moments.map(({ title }, index) => (
                                    <li key={title} className="max-w-16 flex-1">
                                        <button
                                            type="button"
                                            onClick={() => {
                                                setPaused(true);
                                                setStep(index);
                                            }}
                                            aria-label={title}
                                            aria-current={index === step ? 'step' : undefined}
                                            className="flex h-8 w-full items-center"
                                        >
                                            <span
                                                className={`h-1.5 w-full rounded-full ${
                                                    index > step
                                                        ? 'bg-rule'
                                                        : index === step && moment.tone === 'bad'
                                                          ? 'bg-stop'
                                                          : 'bg-sign'
                                                }`}
                                            />
                                        </button>
                                    </li>
                                ))}
                            </ol>
                            {last || paused ? (
                                <MapButton icon="retry" onClick={() => start(what!)}>
                                    Play again
                                </MapButton>
                            ) : (
                                <MapButton pressed={paused} onClick={() => setPaused(true)}>
                                    Pause
                                </MapButton>
                            )}
                            <MapButton onClick={() => setWhat(null)}>Show today</MapButton>
                        </div>
                    </>
                )}
                <div className="flex flex-wrap items-center gap-2" role="group" aria-label="What if">
                    <span className="mr-1 text-sm font-medium">What if&hellip;</span>
                    {choices.map((choice) => (
                        <button
                            key={choice.what}
                            type="button"
                            aria-pressed={choice.what === what}
                            onClick={() => start(choice.what)}
                            className={`min-h-9 rounded-lg border px-3 text-left text-sm ${
                                choice.what === what
                                    ? 'border-sign bg-tint font-medium text-sign'
                                    : 'border-rule bg-white hover:border-sign hover:text-sign'
                            }`}
                        >
                            {choice.label}
                        </button>
                    ))}
                </div>
            </div>
        </section>
    );
}

/** From the place before to this one, where they stand side by side. */
function Way({ on, passed, bad, className }: { on: boolean; passed: boolean; bad: boolean; className: string }) {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 100 8"
            preserveAspectRatio="none"
            className={`absolute top-6 right-[calc(50%+2.25rem)] h-2 w-[calc(100%-4.5rem)] ${className}`}
        >
            <path
                d="M0 4 H100"
                fill="none"
                strokeWidth={passed ? 3 : 2}
                strokeDasharray={on && !bad ? '6 5' : undefined}
                strokeLinecap="round"
                vectorEffect="non-scaling-stroke"
                className={bad ? 'stroke-stop' : on ? 'map-flow stroke-live' : passed ? 'stroke-sign' : 'stroke-rule'}
            />
        </svg>
    );
}

/** What the next agent learns goes round again. */
function Back({ on }: { on: boolean }) {
    return (
        <div aria-hidden="true" className="relative mx-[10%] mb-4 hidden h-7 @3xl:block">
            <svg viewBox="0 0 100 28" preserveAspectRatio="none" className="absolute inset-0 size-full">
                <path
                    d="M100 0 V12 Q100 20 98 20 H2 Q0 20 0 12 V2"
                    fill="none"
                    strokeWidth="2"
                    strokeDasharray="6 5"
                    vectorEffect="non-scaling-stroke"
                    className={on ? 'map-flow stroke-live' : 'stroke-rule'}
                />
            </svg>
            <span className="absolute -top-1.5 -left-2 text-muted">
                <Icon name="arrow" className="size-4 -rotate-90" />
            </span>
            <span className="absolute top-2.5 left-1/2 -translate-x-1/2 bg-white px-3 text-xs text-muted">
                and what it learns goes round again
            </span>
        </div>
    );
}
