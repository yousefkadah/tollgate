import { type ReactNode, createContext, useContext, useEffect, useRef, useState, useSyncExternalStore } from 'react';

import { LogoMark } from '../logos';

/*
 * The live map's drawing: a floor seen from a corner, and the few things that stand on it. Everything
 * is plain SVG. A place on the floor is `[x, y]`, with the floor's centre at `[0, 0]`.
 */

export type Point = [number, number];
export type Tone = 'you' | 'bad' | 'now' | 'done';

const paint = {
    ink: 'var(--color-ink)',
    sign: 'var(--color-sign)',
    live: 'var(--color-live)',
    deep: 'var(--color-live-deep)',
    good: 'var(--color-good)',
    tint: 'var(--color-tint)',
    amber: 'var(--color-amber)',
    stop: 'var(--color-stop)',
    rule: 'var(--color-rule)',
    muted: 'var(--color-muted)',
    white: '#fff',
    amberDeep: '#c99400',
    left: '#c9d8f3',
    right: '#aebfe4',
    quiet: '#8fa1cc',
    path: '#9fb0d6',
};

const toneFill: Record<Tone, string> = { you: paint.amber, bad: paint.stop, now: paint.sign, done: paint.sign };
const toneRing: Record<Tone, string> = { you: paint.amber, bad: paint.stop, now: paint.live, done: paint.live };

const outline = { stroke: paint.ink, strokeWidth: 2.2, strokeLinejoin: 'round' } as const;

/** Where a place on the floor, `up` above it, is drawn. */
export const onFloor = ([x, y]: Point, up = 0): Point => [560 + (x - y) * 26, 292 + (x + y) * 15 - up];

const points = (list: Point[]) => list.map((point) => point.map((n) => n.toFixed(1)).join(',')).join(' ');
const moved = ([x, y]: Point) => `translate(${x.toFixed(1)} ${y.toFixed(1)})`;

/** How much larger labels are drawn, so that they stay readable on a small map. */
const LabelScale = createContext(1);

/** Whether the person asked their system for less motion. */
export function useStill(): boolean {
    return useSyncExternalStore(
        (changed) => {
            const query = window.matchMedia('(prefers-reduced-motion: reduce)');
            query.addEventListener('change', changed);
            return () => query.removeEventListener('change', changed);
        },
        () => window.matchMedia('(prefers-reduced-motion: reduce)').matches,
        () => false,
    );
}

const FULL = { x: -42, y: -96, width: 1166, height: 756 };
/** What a narrow screen shows of the floor at once. */
const CLOSE = { width: 540, height: 430 };
const NARROW = 620;

/** The floor. On a narrow screen it shows only the part around `focus`, and glides when that moves. */
export function Floor({
    label,
    focus,
    paused = false,
    children,
}: {
    label: string;
    focus: Point;
    paused?: boolean;
    children: ReactNode;
}) {
    const svg = useRef<SVGSVGElement>(null);
    const [width, setWidth] = useState(FULL.width);
    useEffect(() => {
        const drawn = svg.current;
        if (!drawn) return;
        const observer = new ResizeObserver(([entry]) => setWidth(entry.contentRect.width));
        observer.observe(drawn);
        return () => observer.disconnect();
    }, []);
    useEffect(() => {
        if (paused) svg.current?.pauseAnimations();
        else svg.current?.unpauseAnimations();
    }, [paused]);

    const narrow = width < NARROW;
    // The first time it is already where it should be: it glides only from there on.
    const [glides, setGlides] = useState(false);
    useEffect(() => {
        const timer = setTimeout(() => setGlides(narrow), 100);
        return () => clearTimeout(timer);
    }, [narrow]);
    const [x, y] = onFloor(focus);
    const within = (from: number, value: number, size: number, of: number) =>
        Math.max(from, Math.min(from + of - size, value - size / 2));
    const shift = narrow
        ? [within(FULL.x, x, CLOSE.width, FULL.width), within(FULL.y, y - 45, CLOSE.height, FULL.height)]
        : [FULL.x, FULL.y];
    const box = narrow ? CLOSE : FULL;
    const labels = Math.min(1.45, Math.max(1, (12.5 * box.width) / (LABEL * Math.max(width, 1))));
    return (
        <svg
            ref={svg}
            viewBox={`0 0 ${box.width} ${box.height}`}
            role="img"
            aria-label={label}
            className={`block h-auto w-full ${paused ? 'map-paused' : ''}`}
        >
            <LabelScale value={labels}>
                <g
                    className={narrow && glides ? 'map-camera' : undefined}
                    style={{ transform: `translate(${-shift[0]}px, ${-shift[1]}px)` }}
                >
                    <path
                        d={Array.from({ length: 21 }, (_, index) => index * 1.5 - 15)
                            .map((n) => {
                                const line = (from: Point, to: Point) =>
                                    `M${points([onFloor(from)])}L${points([onFloor(to)])}`;
                                return line([n, -15], [n, 15]) + line([-15, n], [15, n]);
                            })
                            .join('')}
                        stroke={paint.rule}
                        opacity={0.55}
                    />
                    {children}
                </g>
            </LabelScale>
        </svg>
    );
}

/** The size of a label's text, in the drawing's own units. */
const LABEL = 16.5;

/** A name on the map. `dy` is how far under the place it hangs. */
export function Label({
    at,
    dy = 0,
    dx = 0,
    tone,
    badge,
    children,
}: {
    at: Point;
    dy?: number;
    dx?: number;
    tone?: Tone;
    badge?: 'self' | 'person';
    children: string;
}) {
    const scale = useContext(LabelScale);
    const [x, y] = onFloor(at);
    const width = children.length * 8.9 + 28;
    return (
        <g transform={`translate(${(x + dx).toFixed(1)} ${(y + dy).toFixed(1)}) scale(${scale.toFixed(3)})`}>
            <rect x={-width / 2} y={3} width={width} height={31} rx={15.5} fill={paint.ink} />
            <rect
                x={-width / 2}
                width={width}
                height={31}
                rx={15.5}
                fill={tone ? toneFill[tone] : paint.white}
                {...outline}
            />
            <text
                y={21}
                textAnchor="middle"
                fontSize={LABEL}
                fontWeight={600}
                fill={tone && tone !== 'you' ? paint.white : paint.ink}
            >
                {children}
            </text>
            {badge && (
                <g transform={`translate(${width / 2 + 4} 1)`}>
                    <circle cy={2.5} r={14} fill={paint.ink} />
                    <circle r={14} fill={badge === 'person' ? paint.amber : paint.sign} {...outline} />
                    {badge === 'person' ? (
                        <>
                            <circle cy={-4} r={4} fill={paint.ink} />
                            <path d="M-7 8q0-8 7-8t7 8z" fill={paint.ink} />
                        </>
                    ) : (
                        <path
                            d="M-6-1a6.5 6.5 0 0 1 11-3.5M6 1a6.5 6.5 0 0 1-11 3.5M5.5-8.5v4.5H1M-5.5 8.5V4H-1"
                            fill="none"
                            stroke={paint.white}
                            strokeWidth={2.2}
                            strokeLinecap="round"
                            strokeLinejoin="round"
                        />
                    )}
                </g>
            )}
        </g>
    );
}

/** A count that sits on a label's left, such as how many runs are there. */
export function Count({
    at,
    dy,
    dx = 0,
    value,
    tone,
}: {
    at: Point;
    dy: number;
    dx?: number;
    value: number;
    tone: Tone;
}) {
    const scale = useContext(LabelScale);
    const [x, y] = onFloor(at);
    return (
        <g transform={`translate(${(x + dx).toFixed(1)} ${(y + dy).toFixed(1)}) scale(${scale.toFixed(3)})`}>
            <circle cy={2.5} r={17} fill={paint.ink} />
            <circle r={17} fill={toneFill[tone]} {...outline} />
            <text
                y={6}
                textAnchor="middle"
                fontSize={17}
                fontWeight={700}
                fill={tone === 'you' ? paint.ink : paint.white}
            >
                {value}
            </text>
        </g>
    );
}

/** A box standing on the floor. */
export function Block({
    at: [x, y],
    size: [w, d],
    height,
    up = 0,
    top = paint.white,
    left = paint.tint,
    right = paint.right,
}: {
    at: Point;
    size: Point;
    height: number;
    up?: number;
    top?: string;
    left?: string;
    right?: string;
}) {
    const p = (dx: number, dy: number, z: number) => onFloor([x + dx, y + dy], up + z);
    return (
        <>
            <polygon
                points={points([p(-w, d, 0), p(w, d, 0), p(w, d, height), p(-w, d, height)])}
                fill={left}
                {...outline}
            />
            <polygon
                points={points([p(w, d, 0), p(w, -d, 0), p(w, -d, height), p(w, d, height)])}
                fill={right}
                {...outline}
            />
            <polygon
                points={points([p(-w, d, height), p(w, d, height), p(w, -d, height), p(-w, -d, height)])}
                fill={top}
                {...outline}
            />
        </>
    );
}

/** A room marked on the floor, with its name along the edge. */
export function Room({ at: [x, y], size, name, tone }: { at: Point; size: number; name?: string; tone?: Tone }) {
    const [nameX, nameY] = onFloor([x - size + 0.45, y + size - 0.35]);
    return (
        <>
            <polygon
                points={points([
                    onFloor([x - size, y + size]),
                    onFloor([x + size, y + size]),
                    onFloor([x + size, y - size]),
                    onFloor([x - size, y - size]),
                ])}
                fill={tone === 'bad' ? '#fdeeed' : tone ? paint.tint : '#f3f8ff'}
                stroke={tone === 'bad' ? paint.stop : tone ? paint.sign : paint.quiet}
                strokeWidth={2.4}
                strokeDasharray="9 7"
            />
            {name && (
                <text
                    transform={`matrix(.866 .5 -.866 .5 ${nameX.toFixed(1)} ${nameY.toFixed(1)})`}
                    fontSize={14}
                    fontWeight={700}
                    letterSpacing=".03em"
                    fill="#5f6d96"
                >
                    {name.toUpperCase()}
                </text>
            )}
        </>
    );
}

/** The ring that spreads around the place where something happens now. */
export function Ring({ at, tone, wide = false }: { at: Point; tone: Tone; wide?: boolean }) {
    const [x, y] = onFloor(at);
    return (
        <g transform={moved([x, y + 4])}>
            <ellipse
                className="map-ring"
                rx={wide ? 104 : 62}
                ry={wide ? 60 : 34}
                fill="none"
                stroke={toneRing[tone]}
                strokeWidth={wide ? 6 : 5}
            />
        </g>
    );
}

/** The pin over the place a run is at. */
export function Pin({ at, up, tone }: { at: Point; up: number; tone: Tone }) {
    const [x, y] = onFloor(at);
    return (
        <g className="map-glide" style={{ transform: `translate(${x}px, ${y - up}px)` }}>
            <g className="map-pin">
                <path d="M0 0C-7-10-16-16-16-27a16 16 0 0 1 32 0C16-16 7-10 0 0z" fill={toneFill[tone]} {...outline} />
                <circle cy={-27} r={5.5} fill={paint.white} />
            </g>
        </g>
    );
}

function Stand({ top, side }: { top: string; side: string }) {
    return (
        <>
            <ellipse cy={8} rx={35} ry={17} fill={side} {...outline} />
            <rect x={-35} width={70} height={8} fill={side} />
            <path d="M-35 0v8M35 0v8" {...outline} />
            <ellipse rx={35} ry={17} fill={top} {...outline} />
        </>
    );
}

export type Mood = 'rest' | 'work' | 'bad';

/** An agent. */
export function Robot({ at, mood, scale = 1, by = [0, 0] }: { at: Point; mood: Mood; scale?: number; by?: Point }) {
    const [x, y] = onFloor(at);
    const lit = mood === 'work' ? paint.amber : paint.good;
    const limb = (rx: number, ry: number, w: number, h: number, fill: string, r = 3) => (
        <rect x={rx} y={ry} width={w} height={h} rx={r} fill={fill} {...outline} />
    );
    return (
        <g transform={`${moved([x + by[0], y + by[1] - 4])} scale(${scale})`}>
            <Stand top={paint.live} side={paint.deep} />
            <g className={mood === 'work' ? 'map-bob' : undefined}>
                {limb(-13, -22, 9, 20, '#3b4a7c')}
                {limb(4, -22, 9, 20, '#3b4a7c')}
                {limb(-22, -58, 44, 40, paint.sign, 10)}
                {limb(-31, -53, 10, 27, paint.live, 5)}
                {limb(21, -53, 10, 27, paint.live, 5)}
                <circle cy={-38} r={6.5} fill={lit} {...outline} />
                <path d="M0-96v-11" {...outline} />
                <circle cy={-110} r={5} fill={mood === 'work' ? paint.amber : paint.white} {...outline} />
                {limb(-26, -97, 52, 38, paint.white, 13)}
                <rect x={-19} y={-88} width={38} height={20} rx={9} fill={paint.ink} />
                {mood === 'bad' ? (
                    <path
                        d="M-12-82l7 6m0-6l-7 6M5-82l7 6m0-6l-7 6"
                        stroke="#ff9d96"
                        strokeWidth={2.6}
                        strokeLinecap="round"
                    />
                ) : (
                    <>
                        <circle cx={-8} cy={-78} r={3.6} fill={paint.good} />
                        <circle cx={8} cy={-78} r={3.6} fill={paint.good} />
                    </>
                )}
            </g>
        </g>
    );
}

/** The wall between two agents in one room, with a lock on it that is shut once the tests are there. */
export function TestsWall({ at, by: [dx, dy], shut }: { at: Point; by: Point; shut: boolean }) {
    const [x, y] = onFloor(at);
    return (
        <g transform={moved([x + dx, y + dy])}>
            <polygon
                points="-54,31 54,-31 54,-93 -54,-31"
                fill={shut ? paint.good : paint.white}
                fillOpacity={shut ? 0.9 : 0.6}
                strokeDasharray={shut ? undefined : '7 6'}
                {...outline}
            />
            <g transform="translate(-20 -20)">
                <path
                    d={shut ? 'M-6-4v-5a6 6 0 0 1 12 0v5' : 'M-6-4v-7a6 6 0 0 1 12 0'}
                    fill="none"
                    {...outline}
                    strokeWidth={3}
                />
                <rect
                    x={-10}
                    y={-4}
                    width={20}
                    height={15}
                    rx={3.5}
                    fill={shut ? paint.sign : paint.white}
                    {...outline}
                />
            </g>
        </g>
    );
}

/** The person who decides. Their stand is amber while something waits for them. */
export function Person({ at, waitedFor }: { at: Point; waitedFor: boolean }) {
    const [x, y] = onFloor(at);
    return (
        <g transform={moved([x, y - 4])}>
            <Stand top={waitedFor ? paint.amber : paint.good} side={waitedFor ? paint.amberDeep : '#7ba9dc'} />
            <g className={waitedFor ? 'map-bob' : undefined}>
                <rect x={-13} y={-24} width={10} height={22} rx={3} fill="#26304f" {...outline} />
                <rect x={3} y={-24} width={10} height={22} rx={3} fill="#26304f" {...outline} />
                <path d="M-20-22v-24q0-13 13-13h14q13 0 13 13v24z" fill={paint.white} {...outline} />
                <path d="M-7-59L0-46l7-13" fill={paint.good} {...outline} />
                <rect x={-30} y={-55} width={11} height={29} rx={5.5} fill={paint.white} {...outline} />
                <rect x={19} y={-55} width={11} height={29} rx={5.5} fill={paint.white} {...outline} />
                <circle cy={-76} r={18} fill="#e9b98f" {...outline} />
                <path d="M-18-76q-2-22 18-22t18 22q-6-10-18-10t-18 10z" fill={paint.ink} />
                <circle cx={-6} cy={-73} r={2.4} fill={paint.ink} />
                <circle cx={6} cy={-73} r={2.4} fill={paint.ink} />
                <path d="M-5-66q5 4 10 0" fill="none" stroke={paint.ink} strokeWidth={2} strokeLinecap="round" />
            </g>
        </g>
    );
}

const signs = {
    folder: <path d="M-17-10h12l5 6h17v19h-34z" fill={paint.good} />,
    model: <path d="M0-14l4 10 10 4-10 4-4 10-4-10-10-4 10-4z" fill={paint.live} />,
    request: (
        <>
            <circle cx={-9} cy={-9} r={4.5} fill={paint.white} />
            <circle cx={-9} cy={11} r={4.5} fill={paint.white} />
            <circle cx={10} cy={11} r={4.5} fill={paint.white} />
            <path d="M-9-4V6M10 6V-3q0-6-7-6H0" />
        </>
    ),
    calendar: (
        <>
            <rect x={-19} y={-19} width={38} height={33} rx={5} fill={paint.good} />
            <path d="M-19-8h38M-9-24v9M9-24v9M-7 4l5 5 9-9" />
        </>
    ),
};

export type Sign = keyof typeof signs;

/** A low platform with a sign on it: a repository, a model, a pull request. */
export function Platform({ at, sign, lit = false }: { at: Point; sign: Sign; lit?: boolean }) {
    const [x, y] = onFloor(at, 26);
    return (
        <>
            <Block at={at} size={[1.75, 1.75]} height={24} top={lit ? paint.tint : paint.white} left={paint.left} />
            <g
                transform={moved([x, y])}
                fill="none"
                stroke={paint.ink}
                strokeWidth={2.6}
                strokeLinecap="round"
                strokeLinejoin="round"
            >
                {signs[sign]}
            </g>
        </>
    );
}

/** The machine that runs the checks. */
export function Checker({ at: [x, y], state }: { at: Point; state: 'off' | 'busy' | 'passed' | 'bad' }) {
    const face = (along: number, up: number) => onFloor([x - 1.9 + along, y + 1.5], up);
    const [markX, markY] = face(1.3, 42);
    const lit = state === 'bad' ? '#ff9d96' : state === 'off' ? '#5f6d96' : paint.good;
    return (
        <>
            <Block at={[x, y]} size={[1.9, 1.5]} height={66} />
            <polygon points={points([face(0.35, 58), face(2.3, 58), face(2.3, 24), face(0.35, 24)])} fill={paint.ink} />
            <path
                d={
                    state === 'bad'
                        ? `M${markX - 9} ${markY - 9}l18 20m0-14l-18 8`
                        : `M${markX - 13} ${markY - 4}l9 13 17-9`
                }
                fill="none"
                stroke={lit}
                strokeWidth={4}
                strokeLinecap="round"
                strokeLinejoin="round"
                className={state === 'busy' ? 'map-blink' : undefined}
            />
            {[2.7, 3.2].map((along) => {
                const [cx, cy] = face(along, 46);
                return (
                    <circle
                        key={along}
                        cx={cx}
                        cy={cy}
                        r={5}
                        fill={state === 'off' ? paint.white : lit}
                        className={state === 'busy' ? 'map-blink' : undefined}
                        {...outline}
                    />
                );
            })}
        </>
    );
}

/** The gate house and its barrier, which only the scope check opens. */
export function Gate({ at: [x, y], state }: { at: Point; state: 'idle' | 'open' | 'bad' }) {
    const [windowX, windowY] = onFloor([x - 1.4, y - 0.3], 38);
    const [postX, postY] = onFloor([x - 2.2, y + 1.5]);
    return (
        <>
            <Block
                at={[x - 1.4, y - 1.4]}
                size={[1.1, 1.1]}
                height={58}
                top={paint.sign}
                left={paint.white}
                right={paint.tint}
            />
            <path d={`M${windowX - 14} ${windowY - 13}l28 16v16l-28-16z`} fill={paint.good} {...outline} />
            <g transform={moved([postX, postY])}>
                <rect x={-6} y={-42} width={12} height={44} rx={3} fill={paint.ink} />
                <g
                    className="map-arm"
                    style={{ transformOrigin: '0 -36px', transform: `rotate(${state === 'open' ? -92 : 0}deg)` }}
                >
                    <path d="M0-36L112 28.5" stroke={paint.ink} strokeWidth={14} strokeLinecap="round" />
                    <path
                        d="M0-36L112 28.5"
                        stroke={state === 'bad' ? '#ff9d96' : paint.amber}
                        strokeWidth={8.5}
                        strokeDasharray="17 13"
                    />
                </g>
                <circle
                    cy={-36}
                    r={8.5}
                    fill={state === 'bad' ? paint.stop : state === 'open' ? paint.good : paint.white}
                    {...outline}
                />
            </g>
        </>
    );
}

/** Tollgate itself, in the middle of everything it connects. */
export function Tower({ at }: { at: Point }) {
    const [x, y] = onFloor(at);
    const [windowX, windowY] = onFloor([at[0] - 0.1, at[1] + 1.35], 56);
    return (
        <>
            <Block at={at} size={[2.3, 2.3]} height={20} top={paint.tint} left={paint.live} right={paint.deep} />
            <Block
                at={at}
                size={[1.35, 1.35]}
                height={66}
                up={20}
                top={paint.sign}
                left={paint.white}
                right={paint.tint}
            />
            <path d={`M${windowX - 20} ${windowY - 12}l40 23v17l-40-23z`} fill={paint.good} {...outline} />
            <path d={`M${x} ${y - 86}v-34`} {...outline} />
            <circle cx={x} cy={y - 126} r={9} fill={paint.amber} {...outline} />
        </>
    );
}

/** A service's logo on a tile, `by` some way from its place. */
export function Tile({ at, by, service, size = 19 }: { at: Point; by: Point; service: string; size?: number }) {
    const [x, y] = onFloor(at);
    const inner = size * 1.16;
    return (
        <g transform={moved([x + by[0] - size, y + by[1] - size])}>
            <rect y={3} width={2 * size} height={2 * size} rx={9} fill={paint.ink} />
            <rect width={2 * size} height={2 * size} rx={9} fill={paint.white} {...outline} />
            <svg x={size - inner / 2} y={size - inner / 2} width={inner} height={inner}>
                <LogoMark service={service} />
            </svg>
        </g>
    );
}

export type PathState = 'idle' | 'passed' | 'on' | 'you' | 'bad';

const pathColor: Record<PathState, string> = {
    idle: paint.path,
    passed: paint.sign,
    on: paint.sign,
    you: paint.amberDeep,
    bad: paint.stop,
};

/** A way between two places, with an arrow at its end. */
export function Way({ from, to, state }: { from: Point; to: Point; state: PathState }) {
    const [start, end] = [onFloor(from), onFloor(to)];
    const angle = (Math.atan2(end[1] - start[1], end[0] - start[0]) * 180) / Math.PI;
    const moving = state !== 'idle' && state !== 'passed';
    return (
        <g>
            <path
                d={`M${points([start])}L${points([end])}`}
                stroke={pathColor[state]}
                strokeWidth={moving ? 4.5 : 3}
                strokeLinecap="round"
                strokeDasharray={moving ? '14 8' : state === 'idle' ? '4 7' : undefined}
                className={moving ? 'map-flow' : undefined}
            />
            <path
                d="M-13-7.5L1 0l-14 7.5z"
                fill={pathColor[state]}
                transform={`${moved(end)} rotate(${angle.toFixed(1)})`}
            />
        </g>
    );
}

const packets = {
    ticket: (
        <>
            <path d="M-17-10h34v6a4 4 0 0 0 0 8v6h-34V4a4 4 0 0 0 0-8z" fill={paint.white} />
            <path d="M-8-3H7M-8 3H2" stroke={paint.sign} strokeWidth={2.4} />
        </>
    ),
    copy: (
        <>
            <path d="M0-15l15 8v15L0 16l-15-8V-7z" fill={paint.good} />
            <path d="M-15-7L0 1l15-8M0 1v15" fill="none" />
        </>
    ),
    change: (
        <>
            <rect x={-13} y={-16} width={26} height={32} rx={4} fill={paint.white} />
            <path d="M-7-7h9M-2.5-11.5v9" stroke={paint.sign} strokeWidth={2.6} />
            <path d="M-7 7h14" stroke={paint.stop} strokeWidth={2.6} />
        </>
    ),
    talk: (
        <>
            <path d="M-14-11h28v18H-3l-7 7V7h-4z" fill={paint.live} />
            <path d="M-7-2H7" stroke={paint.white} strokeWidth={2.6} strokeDasharray="1 5.5" />
        </>
    ),
    result: (
        <>
            <rect x={-13} y={-16} width={26} height={32} rx={4} fill={paint.tint} />
            <path d="M-7 0l5 5 9-10" fill="none" stroke={paint.sign} strokeWidth={3} />
        </>
    ),
    note: (
        <>
            <path d="M-14-14h28V6L6 14h-20z" fill={paint.amber} />
            <path d="M-8-6H8M-8 1H3" strokeWidth={2.2} />
        </>
    ),
};

export type PacketKind = keyof typeof packets;

export const packetNames: Record<PacketKind, string> = {
    ticket: 'work to do',
    copy: 'sealed copy',
    change: 'the change',
    talk: 'talk with the model',
    result: 'results',
    note: 'your notes',
};

function PacketShape({ kind }: { kind: PacketKind }) {
    return (
        <g stroke={paint.ink} strokeWidth={2} strokeLinecap="round" strokeLinejoin="round">
            {packets[kind]}
        </g>
    );
}

const SECONDS = 2.4;

/** What travels along a way. It stands halfway for people who asked for less motion. */
export function Packets({
    from,
    to,
    kind,
    both = false,
}: {
    from: Point;
    to: Point;
    kind: PacketKind;
    both?: boolean;
}) {
    const still = useStill();
    const [start, end] = [onFloor(from, 16), onFloor(to, 16)];
    if (still) {
        return (
            <g transform={moved([(start[0] + end[0]) / 2, (start[1] + end[1]) / 2])}>
                <PacketShape kind={kind} />
            </g>
        );
    }
    return [0, 1].map((turn) => {
        const [a, b] = both && turn === 1 ? [end, start] : [start, end];
        const timing = {
            dur: `${SECONDS}s`,
            begin: `-${(turn * SECONDS) / 2}s`,
            repeatCount: 'indefinite',
        };
        return (
            <g key={turn}>
                <PacketShape kind={kind} />
                <animateMotion
                    path={`M${points([a])}L${points([b])}`}
                    calcMode="spline"
                    keyPoints="0;1"
                    keyTimes="0;1"
                    keySplines=".4 0 .6 1"
                    {...timing}
                />
                <animate attributeName="opacity" values="0;1;1;0" keyTimes="0;.12;.88;1" {...timing} />
            </g>
        );
    });
}

/** A packet that got no further than `at`. */
export function Held({ at, kind }: { at: Point; kind: PacketKind }) {
    return (
        <g transform={moved(onFloor(at, 16))}>
            <PacketShape kind={kind} />
        </g>
    );
}

export interface NoteRow {
    text: string;
    mark: 'ok' | 'no' | 'busy';
    /** Whether it is the one at work now. */
    now?: boolean;
}

/** A card beside a place: what is looked at there, line by line. */
export function Note({ x, y, title, rows }: { x: number; y: number; title: string; rows: NoteRow[] }) {
    const width = Math.max(title.length * 7.6, ...rows.map((row) => row.text.length * 8.6 + 24)) + 32;
    const height = 40 + rows.length * 27;
    return (
        <g transform={moved([Math.min(x, FULL.x + FULL.width - width - 12), y])}>
            <rect y={4} width={width} height={height} rx={12} fill={paint.ink} />
            <rect width={width} height={height} rx={12} fill={paint.white} {...outline} />
            <text x={16} y={25} fontSize={14.5} fill={paint.muted}>
                {title}
            </text>
            {rows.map((row, index) => (
                <g key={row.text} transform={`translate(16 ${50 + index * 27})`}>
                    <path
                        d={row.mark === 'no' ? 'M1-11l10 10M11-11L1-1' : row.mark === 'ok' ? 'M0-6l5 5 8-9' : 'M2-6h9'}
                        fill="none"
                        stroke={row.mark === 'no' ? paint.stop : row.mark === 'ok' ? paint.sign : paint.quiet}
                        strokeWidth={3}
                        strokeLinecap="round"
                        strokeLinejoin="round"
                        className={row.now ? 'map-blink' : undefined}
                    />
                    <text x={24} fontSize={LABEL} fontWeight={row.now ? 700 : undefined} fill={paint.ink}>
                        {row.text}
                    </text>
                </g>
            ))}
        </g>
    );
}

/** The circle of a loop, open where it starts again, with what it counts in the middle. */
export function LoopMark({ at, title, note, again }: { at: Point; title: string; note: string; again: boolean }) {
    const [x, y] = onFloor(at);
    const color = again ? paint.amber : paint.good;
    return (
        <g>
            <ellipse
                cx={x}
                cy={y}
                rx={98}
                ry={56}
                fill="none"
                stroke={color}
                strokeWidth={9}
                strokeDasharray="420 60"
                strokeLinecap="round"
            />
            <path d={`M${x + 80} ${y + 20}l10 18 14-16z`} fill={color} />
            <text x={x} y={y - 1} textAnchor="middle" fontSize={21} fontWeight={700} fill={paint.ink}>
                {title}
            </text>
            <text x={x} y={y + 20} textAnchor="middle" fontSize={14.5} fill={paint.muted}>
                {note}
            </text>
        </g>
    );
}

/** What the travelling marks mean. */
export function Legend({ kinds }: { kinds: PacketKind[] }) {
    return (
        <ul className="flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted" aria-hidden="true">
            {kinds.map((kind) => (
                <li key={kind} className="flex items-center gap-1.5 whitespace-nowrap">
                    <svg viewBox="-18 -18 36 36" className="size-4.5">
                        <PacketShape kind={kind} />
                    </svg>
                    {packetNames[kind]}
                </li>
            ))}
        </ul>
    );
}

/** One fact in the row over a map. */
export function Chip({ label, tone, children }: { label: string; tone?: Tone; children: ReactNode }) {
    const frame =
        tone === 'you'
            ? 'border-amber bg-amber/10'
            : tone === 'bad'
              ? 'border-stop bg-stop/10'
              : 'border-rule bg-white';
    return (
        <li className={`min-w-24 flex-1 rounded-lg border px-3 py-1.5 sm:min-w-28 sm:flex-none ${frame}`}>
            <span className="block text-xs text-muted">{label}</span>
            <span className="block text-sm font-semibold">{children}</span>
        </li>
    );
}
