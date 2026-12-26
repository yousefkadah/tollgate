import { useLayoutEffect, useRef, useState } from 'react';

import { Icon, type IconName } from '../icons';
import { LogoMark } from '../logos';
import { HEIGHT, type Home, type HomeKey, wayOf } from './way';

const signs: Record<HomeKey, IconName> = {
    folder: 'folder',
    committed: 'commit',
    pushed: 'upload',
    merged: 'merged',
};

/** How far below its sign a stop's road is. */
const POST = 30;

function useWidth() {
    const ref = useRef<HTMLDivElement>(null);
    const [width, setWidth] = useState(800);
    useLayoutEffect(() => {
        const node = ref.current;
        if (!node) return;
        const measure = () => setWidth(Math.max(240, Math.round(node.clientWidth)));
        measure();
        const watch = new ResizeObserver(measure);
        watch.observe(node);
        return () => watch.disconnect();
    }, []);
    return [ref, width] as const;
}

/**
 * The way of the change: it turns off the main road onto a branch, passes a sign for each step, and
 * joins the main road where it is merged. The truck stands at the last step done, or at the one
 * `shown`.
 */
export function Picture({ home, shown }: { home: Home; shown: HomeKey | null }) {
    const [ref, width] = useWidth();
    const { path, stops } = wayOf(
        home.steps.map((step) => step.key),
        width,
    );
    const done = home.steps.filter((step) => step.state === 'done').length;
    const at = (index: number) => (index < 0 ? Math.min(0.06, stops[0].at / 3) : stops[index].at);
    const behind = done === home.steps.length ? 1 : at(done - 1);
    const stands = shown === null ? at(done - 1) : at(home.steps.findIndex((step) => step.key === shown));
    const main = stops.find((_, index) => home.steps[index].key === 'merged')?.y ?? HEIGHT - 32;
    const side = Math.min(...stops.map((stop) => stop.y));
    return (
        <div ref={ref} className="relative overflow-hidden" style={{ height: HEIGHT }} aria-hidden="true">
            <svg width={width} height={HEIGHT} className="absolute inset-0">
                <g fill="none" strokeWidth="22">
                    <path d={`M0 ${main}H${width}`} className="stroke-rule" />
                    <path d={path} className="stroke-rule" strokeLinejoin="round" />
                    <path
                        d={path}
                        className="stroke-sign transition-[stroke-dasharray] duration-1000 motion-reduce:transition-none"
                        pathLength={1}
                        strokeDasharray={`${behind} 1`}
                        strokeLinejoin="round"
                    />
                </g>
                <g fill="none" stroke="#fff" strokeWidth="2" strokeDasharray="9 9">
                    <path d={`M0 ${main}H${width}`} />
                    <path d={path} />
                </g>
                {stops.map(({ x, y }, index) => (
                    <path
                        key={home.steps[index].key}
                        d={`M${x} ${y - 11}v${11 - POST}`}
                        className="stroke-muted"
                        strokeWidth="2.5"
                    />
                ))}
                <g
                    className="transition-[offset-distance] duration-1000 ease-in-out motion-reduce:transition-none"
                    style={{ offsetPath: `path("${path}")`, offsetDistance: `${stands * 100}%` }}
                >
                    <Truck />
                </g>
            </svg>
            {stops.map(({ x, y }, index) => {
                const { key, state } = home.steps[index];
                return (
                    <span
                        key={key}
                        className={`absolute flex size-9 -translate-x-1/2 -translate-y-full items-center justify-center rounded-lg border-2 bg-white ${
                            key === shown
                                ? 'border-amber'
                                : state === 'done'
                                  ? 'border-sign text-sign'
                                  : state === 'current'
                                    ? 'border-live text-live-deep'
                                    : 'border-rule text-muted'
                        }`}
                        style={{ left: x, top: y - POST + 6 }}
                    >
                        {key === 'pushed' && home.host ? (
                            <span className="size-5">
                                <LogoMark service={home.host} />
                            </span>
                        ) : (
                            <Icon name={signs[key]} className="size-4.5" />
                        )}
                    </span>
                );
            })}
            {width >= 520 && stops.length > 1 && (
                <span
                    className="absolute max-w-[40%] -translate-x-1/2 truncate font-mono text-xs text-muted"
                    style={{ left: (stops[0].x + stops[1].x) / 2, top: side + 15 }}
                >
                    {home.branch}
                </span>
            )}
            <span
                className="absolute left-2 max-w-1/2 truncate font-mono text-xs text-muted"
                style={{ top: main + 14 }}
            >
                {home.target ?? 'The project'}
            </span>
        </div>
    );
}

/** A small truck from above that drives to the right, with the change on it. */
function Truck() {
    return (
        <g>
            <rect x="-19" y="-8" width="38" height="16" rx="4" className="fill-ink/20" transform="translate(1.5 2.5)" />
            <rect x="-19" y="-8" width="26" height="16" rx="2.5" className="fill-amber" />
            <rect x="8" y="-7" width="11" height="14" rx="3" className="fill-white stroke-ink" strokeWidth="1.5" />
            <rect x="12.5" y="-5" width="3" height="10" rx="1" className="fill-ink" />
            <path d="M-11 0l3.5 3.5 6-7" fill="none" className="stroke-ink" strokeWidth="2" strokeLinecap="round" />
        </g>
    );
}
