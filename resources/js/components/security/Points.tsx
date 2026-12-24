import { type ReactNode, useId, useState } from 'react';

import { SeverityBadge } from '../changes/Findings';
import type { GoTo } from '../changes/Guide';
import { Text } from '../changes/Text';
import { Icon, type IconName } from '../icons';
import { type Place, type Point, type PointState, type Topic, isOpen, sorted, standing, topicIcon } from './types';

const marks: Record<PointState | 'nobody', { icon: IconName | null; look: string; bar: string; says: string }> = {
    open: { icon: 'close', look: 'bg-stop text-white', bar: 'bg-stop', says: 'Open' },
    unanswered: { icon: 'warning', look: 'bg-amber text-ink', bar: 'bg-amber', says: 'Not answered' },
    met: { icon: 'check', look: 'bg-sign text-white', bar: 'bg-sign', says: 'Met' },
    not_relevant: { icon: null, look: 'bg-paper text-muted', bar: 'bg-rule', says: 'Not about this' },
    nobody: { icon: null, look: 'border-2 border-rule bg-white', bar: 'bg-rule', says: 'Not checked' },
};

const markOf = (point: Point) => marks[point.state ?? 'nobody'];

/** One short bar for each point, in the colour of how it stands. */
export function Meter({ points, className = '' }: { points: Point[]; className?: string }) {
    const says = standing(points);
    return (
        <span
            role="img"
            aria-label={says || `${points.length} points, not checked yet`}
            title={says || undefined}
            className={`flex h-2 gap-0.5 ${className}`}
        >
            {sorted(points).map((point) => (
                <span
                    key={point.key}
                    className={`h-full flex-1 rounded-full transition-colors duration-500 ${markOf(point).bar}`}
                />
            ))}
        </span>
    );
}

/** The picture of a list, in a tile of its own. */
export function TopicTile({ topic, on = false }: { topic: string; on?: boolean }) {
    return (
        <span
            aria-hidden="true"
            className={`flex size-9 shrink-0 items-center justify-center rounded-lg ${on ? 'bg-sign text-white' : 'bg-tint text-sign'}`}
        >
            <Icon name={topicIcon(topic)} className="size-5" />
        </span>
    );
}

function PlaceLink({ place, goTo }: { place: Place; goTo?: GoTo }) {
    const go = goTo?.(place);
    const text = `${place.path}${place.line ? `:${place.line}` : ''}`;
    const look = 'max-w-full rounded-md bg-paper px-2 py-1 text-left font-mono text-xs break-all';
    return go ? (
        <button type="button" onClick={go} className={`${look} text-sign hover:underline`}>
            <Text text={text} />
        </button>
    ) : (
        <span className={`${look} text-muted`}>
            <Text text={text} />
        </span>
    );
}

/** One point: what it asks, how it stands, and what to do where it is open. */
function PointRow({ point, goTo }: { point: Point; goTo?: GoTo }) {
    const id = useId();
    const [shown, setShown] = useState(false);
    const open = isOpen(point);
    const mark = markOf(point);
    const places = point.places ?? [];
    return (
        <li className="flex gap-3 py-3">
            <span
                className={`mt-0.5 flex size-5 shrink-0 items-center justify-center rounded-full ${mark.look}`}
                title={mark.says}
            >
                {mark.icon ? (
                    <Icon name={mark.icon} className="size-3" />
                ) : (
                    point.state && <span aria-hidden="true">–</span>
                )}
                <span className="sr-only">{mark.says}: </span>
            </span>
            <div className="min-w-0 flex-1 text-sm">
                <div className="flex flex-wrap items-start gap-x-3 gap-y-1">
                    <button
                        type="button"
                        aria-expanded={shown}
                        aria-controls={id}
                        onClick={() => setShown(!shown)}
                        className={`min-w-0 flex-1 basis-40 text-left break-words hover:text-sign ${open ? 'font-medium' : ''}`}
                    >
                        <Text text={point.title} />
                    </button>
                    {open && <SeverityBadge severity={point.weight} />}
                </div>
                {shown && (
                    <p id={id} className="mt-1 break-words text-muted">
                        <Text text={point.detail} />
                    </p>
                )}
                {point.state === 'unanswered' && (
                    <p className="mt-1 text-muted">The check said nothing about this one. Look at it yourself.</p>
                )}
                {point.why && (open || shown) && (
                    <p className="mt-1 break-words">
                        <Text text={point.why} />
                    </p>
                )}
                {open && point.fix && (
                    <p className="mt-2 rounded-lg bg-tint px-3 py-2 break-words">
                        <span className="block text-xs text-muted">What to do</span>
                        <Text text={point.fix} />
                    </p>
                )}
                {places.length > 0 && (open || shown) && (
                    <span className="mt-2 flex flex-wrap gap-1.5">
                        {places.map((place, index) => (
                            <PlaceLink key={index} place={place} goTo={goTo} />
                        ))}
                    </span>
                )}
            </div>
        </li>
    );
}

/**
 * A list with how each point stands: what is open in full, and the others folded up. `folded` where
 * the open ones already stand somewhere else on the page.
 */
export function TopicCard({
    topic,
    says,
    goTo,
    folded = false,
}: {
    topic: Topic;
    says?: ReactNode;
    goTo?: GoTo;
    folded?: boolean;
}) {
    const all = sorted(topic.points);
    const open = folded ? [] : all.filter(isOpen);
    const rest = folded ? all : all.filter((point) => !isOpen(point));
    const checked = topic.points.some((point) => point.state);
    return (
        <article className="rounded-xl border border-rule bg-white p-4 shadow-sm sm:p-5" aria-label={topic.name}>
            <div className="flex items-start gap-3">
                <TopicTile topic={topic.key} />
                <div className="min-w-0 flex-1">
                    <h3 className="font-medium">{topic.name}</h3>
                    <p className="text-xs break-words text-muted">{says ?? topic.about}</p>
                </div>
            </div>
            <Meter points={topic.points} className="mt-3" />
            {open.length > 0 && (
                <ul className="mt-1 divide-y divide-rule">
                    {open.map((point) => (
                        <PointRow key={point.key} point={point} goTo={goTo} />
                    ))}
                </ul>
            )}
            {rest.length > 0 && (
                <details className="group mt-2 text-sm">
                    <summary className="flex min-h-10 cursor-pointer list-none items-center gap-2 text-muted hover:text-sign">
                        <Icon name="arrow" className="size-4 shrink-0 rotate-90 group-open:-rotate-90" />
                        {checked
                            ? all.some(isOpen)
                                ? standing(rest)
                                : rest.some((point) => point.state === 'met')
                                  ? `All fine: ${standing(rest)}`
                                  : 'Nothing here is about this list'
                            : `Its ${rest.length} points`}
                    </summary>
                    <ul className="divide-y divide-rule border-t border-rule">
                        {rest.map((point) => (
                            <PointRow key={point.key} point={point} goTo={goTo} />
                        ))}
                    </ul>
                </details>
            )}
        </article>
    );
}
