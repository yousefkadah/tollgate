import { useEffect, useRef, useState } from 'react';

import { Icon } from '../icons';
import { useStill } from '../map/drawing';
import { FlatRoadway, FlatTruck } from '../road/FlatTruck';
import type { State } from './cast';
import { type Figure, type Look, type Stand, lookOf, underWay } from './road';

/** How long the truck takes from one place to the next. */
const DRIVE_MS = 1100;

const faces: Record<Look, string> = {
    ahead: 'border-rule bg-white text-muted',
    on: 'border-sign bg-sign text-white',
    you: 'border-amber bg-amber text-ink',
    ok: 'border-good bg-good text-ink',
    bad: 'border-stop bg-stop text-white',
    off: 'border-rule bg-paper text-muted',
};

const spoken: Record<Look, string> = {
    ahead: 'not yet',
    on: 'at work',
    you: 'waited for',
    ok: 'done',
    bad: 'turned back here',
    off: 'stopped',
};

const tags = { bad: 'bg-stop text-white', you: 'bg-amber text-ink', now: 'bg-ink text-white' };

/**
 * Drives the truck through what a story shows: along every place on its way when time goes on, and
 * straight there when somebody picks a moment. `rests` is called once it stands.
 */
export function useTruck({
    story,
    stands,
    index,
    on,
    rests,
}: {
    /** Which story it is, so that another one starts anew. */
    story: string;
    stands: Stand[][];
    index: number;
    /** Whether time went on by itself. */
    on: boolean;
    rests: () => void;
}) {
    const still = useStill();
    const last = (way: Stand[]) => way[way.length - 1];
    const now = `${story}/${index}`;
    const [truck, setTruck] = useState({ stand: last(stands[index]), turned: false, moving: false, there: now });
    const shown = useRef({ story, index });
    useEffect(() => {
        const was = shown.current;
        const same = was.story === story;
        shown.current = { story, index };
        const way =
            still || !on || (same && index < was.index)
                ? [last(stands[index])]
                : same
                  ? stands.slice(was.index + 1, index + 1).flat()
                  : stands.slice(0, index + 1).flat();
        const to = (stand: Stand, more: { moving: boolean; there?: string }) =>
            setTruck((before) => ({
                ...before,
                stand,
                turned: stand.x === before.stand.x ? before.turned : stand.x < before.stand.x,
                ...more,
            }));
        const timers = way.map((stand, place) => setTimeout(() => to(stand, { moving: true }), place * DRIVE_MS));
        const end = setTimeout(
            () => {
                const stand = last(stands[index]);
                to(stand, { moving: false, there: now });
                // Back at the first place, there is only one way to go.
                if (stand.x === stands[0][0].x) {
                    setTruck((before) => ({ ...before, turned: false }));
                }
                rests();
            },
            still ? 0 : way.length * DRIVE_MS,
        );
        return () => [...timers, end].forEach(clearTimeout);
    }, [now, still]);
    // What it carries can change while it stands.
    return truck.there === now ? { ...truck, stand: last(stands[index]) } : truck;
}

/**
 * Everyone who works on a task in a row, and the truck that carries the work from each to the next.
 * Each of them is a button that says what they get and what they give.
 */
export function CrewRoad({
    figures,
    looks,
    states = {},
    truck: { stand, turned, moving },
    picked,
    onPick,
    label,
}: {
    figures: Figure[];
    looks: Record<string, Look>;
    /** How each agent stands, where several stand together. */
    states?: Record<string, State>;
    truck: { stand: Stand; turned: boolean; moving: boolean };
    /** The agent, or whoever else, whose card is open. */
    picked: string | null;
    onPick: (key: string) => void;
    /** What it shows, in words. */
    label: string;
}) {
    const column = { gridTemplateColumns: `repeat(${figures.length}, minmax(0, 1fr))` };
    const at = { left: `${stand.x * 100}%` };
    const now = moving ? underWay(looks, figures, stand) : looks;
    return (
        <div>
            <p className="sr-only">{label}</p>
            <ul style={column} className="grid grid-rows-[1fr_auto] px-1 pt-5">
                {figures.map((figure) => {
                    const { key, icon, name, does, members } = figure;
                    const look = now[key];
                    if (members.length > 1) {
                        return (
                            <li key={key} className="row-span-2 grid grid-rows-subgrid gap-y-1.5">
                                <ul className="flex flex-wrap content-end justify-center gap-1 self-end px-0.5 @3xl:flex-col @3xl:flex-nowrap @3xl:items-center">
                                    {members.map((member) => {
                                        const own = moving ? look : lookOf(states[member.key] ?? member.state);
                                        return (
                                            <li key={member.key} className="max-w-full">
                                                <button
                                                    type="button"
                                                    aria-pressed={picked === member.key}
                                                    title={member.name}
                                                    onClick={() => onPick(member.key)}
                                                    className={`flex h-8 min-w-6 items-center justify-center gap-1.5 rounded-lg border-2 px-1 transition-colors duration-300 @3xl:px-2.5 ${faces[own]} ${ringOf(picked === member.key)}`}
                                                >
                                                    <Icon name={icon} className="size-3.5 shrink-0" />
                                                    <span className="sr-only text-sm font-medium @3xl:not-sr-only @3xl:max-w-28 @3xl:truncate">
                                                        {member.name}
                                                    </span>
                                                    <span className="sr-only">, {spoken[own]}</span>
                                                </button>
                                            </li>
                                        );
                                    })}
                                </ul>
                                <p className="text-center">
                                    <Name name={name} does={does} />
                                </p>
                            </li>
                        );
                    }
                    const which = members[0]?.key ?? key;
                    return (
                        <li key={key} className="row-span-2 grid grid-rows-subgrid">
                            <button
                                type="button"
                                aria-pressed={picked === which}
                                onClick={() => onPick(which)}
                                className="group row-span-2 grid grid-rows-subgrid justify-items-center gap-y-1.5 rounded-lg px-0.5 text-center"
                            >
                                <span
                                    className={`flex size-10 items-center justify-center self-end border-2 transition-colors duration-300 @xl:size-14 ${
                                        key === 'person' ? 'rounded-full' : 'rounded-2xl'
                                    } ${faces[look]} ${look === 'ahead' ? 'group-hover:border-sign' : ''} ${ringOf(picked === which)}`}
                                >
                                    <span className={look === 'on' ? 'map-bob' : ''}>
                                        <Icon name={icon} className="size-5 @xl:size-6" />
                                    </span>
                                </span>
                                <span>
                                    <Name name={name} does={does} />
                                    <span className="sr-only">, {spoken[look]}</span>
                                </span>
                            </button>
                        </li>
                    );
                })}
            </ul>
            <div aria-hidden="true" className="relative mt-3 h-20 overflow-hidden @xl:h-24">
                <FlatRoadway className="h-7 @xl:h-8" />
                <span
                    style={{ left: `clamp(38px, ${stand.x * 100}%, 100% - 38px)` }}
                    className="absolute bottom-3 -translate-x-1/2 motion-safe:transition-[left] motion-safe:duration-1000 motion-safe:ease-in-out @xl:bottom-3.5"
                >
                    <FlatTruck moving={moving} turned={turned} className="h-8 w-18 @xl:h-11 @xl:w-24">
                        <rect
                            x={9}
                            y={5}
                            width={48}
                            height={17}
                            rx={2}
                            className={`stroke-ink ${stand.tone === 'bad' ? 'fill-stop' : 'fill-amber'}`}
                            strokeWidth={2}
                        />
                    </FlatTruck>
                </span>
                <span
                    style={{ ...at, transform: `translateX(${over(stand.x)})` }}
                    className={`absolute top-0 max-w-60 truncate rounded-md px-2 py-0.5 text-xs font-medium motion-safe:transition-[left,transform] motion-safe:duration-1000 motion-safe:ease-in-out @xl:text-sm ${tags[stand.tone ?? 'now']}`}
                >
                    {stand.tag}
                </span>
            </div>
        </div>
    );
}

/** Where the words above the truck go: to its middle, or as close to that as the edges of the road let them. */
const over = (x: number) => `clamp(calc(${-x} * 100cqw + 8px), -50%, calc(${1 - x} * 100cqw - 100% - 8px))`;

const ringOf = (picked: boolean) => (picked ? 'ring-2 ring-ink ring-offset-2' : '');

function Name({ name, does }: { name: string; does: string }) {
    return (
        <>
            <span className="block text-xs leading-tight font-semibold break-words @xl:text-sm">{name}</span>
            <span className="hidden text-xs text-balance text-muted @xl:block">{does}</span>
        </>
    );
}
