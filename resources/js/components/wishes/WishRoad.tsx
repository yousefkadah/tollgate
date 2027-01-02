import type { CSSProperties } from 'react';

import { Icon, type IconName } from '../icons';
import { useChoice } from '../projects/choice';
import { useWidth } from '../useWidth';
import { type Layout, type Station, layoutOf, shareAt } from './road';
import type { Scene, Tone, Truck } from './scene';

/** A project's letters and color, which the example has of its own. */
export type MarkOf = (project: number) => { letters: string; color: string } | undefined;

const headings: [Station, string][] = [
    ['build', 'Build'],
    ['checks', 'Checks'],
    ['approve', 'Your yes'],
    ['project', 'Project'],
];

/** What a station beside the road says: nobody was there yet, someone is, all went through, or it stopped one. */
type Look = 'idle' | 'now' | 'done' | 'you' | 'bad';

const order = ['wish', 'yes', 'waits', 'build', 'checks', 'approve', 'after', 'project'];

function lookOf(trucks: Truck[], station: Station): Look {
    const here = trucks.filter(({ stop }) => stop === station);
    const tone = (['bad', 'you', 'plain'] satisfies Tone[]).find((one) => here.some((truck) => truck.tone === one));
    if (tone) return tone === 'plain' ? 'now' : tone;
    const past = trucks.some(({ stop }) => order.indexOf(stop) > order.indexOf(station));
    return past ? 'done' : 'idle';
}

/**
 * The road from a wish to the projects: the agent that reads goes from house to house, each task
 * is a truck on the lane of its project, and nothing passes a gate without a person's yes. What
 * it shows is said in words beside it.
 */
export function WishRoad({ scene, markOf }: { scene: Scene; markOf?: MarkOf }) {
    const [ref, width] = useWidth();
    const { mark } = useChoice();
    const marked = markOf ?? mark;
    const { lanes, trucks, wish, gate, robot } = scene;
    const layout = layoutOf(width, lanes.length);
    const { narrow, trunk, stations } = layout;
    const usedFirst = lanes.map((_, index) => index).sort((a, b) => Number(lanes[a].used) - Number(lanes[b].used));
    const label = 'absolute text-xs whitespace-nowrap text-muted';
    const firstUsed = lanes.findIndex(({ used }) => used);
    return (
        <div ref={ref} className="relative overflow-hidden" style={{ height: layout.height }} aria-hidden="true">
            <svg width={width} height={layout.height} className="absolute inset-0">
                <g fill="none">
                    {usedFirst.map((index) => (
                        <path
                            key={index}
                            d={layout.lanes[index].path}
                            className={lanes[index].used ? 'stroke-ink' : 'stroke-rule'}
                            strokeWidth={lanes[index].used ? 30 : 8}
                        />
                    ))}
                    <path d={trunk.path} className="stroke-ink" strokeWidth="30" />
                    <g stroke="#fff" strokeOpacity="0.5" strokeWidth="2" strokeDasharray="10 10">
                        {lanes.map(({ used }, index) => used && <path key={index} d={layout.lanes[index].path} />)}
                    </g>
                </g>
                {lanes.map(({ project, used }, index) => (
                    <House
                        key={project}
                        x={stations.project}
                        y={layout.lanes[index].y}
                        mark={marked(project)}
                        faint={!used}
                        arrived={isHome(trucks.filter(({ lane }) => lane === index))}
                    />
                ))}
                {wish && <WishTruck layout={layout} at={wish} lanes={lanes.length} />}
                {trucks.map((truck, index) => (
                    <TaskTruck
                        key={truck.number}
                        truck={truck}
                        index={index}
                        layout={layout}
                        trucks={trucks}
                        color={marked(lanes[truck.lane].project)?.color}
                    />
                ))}
                <Gate
                    {...trunk.yes}
                    upright={narrow}
                    look={gate === 'open' ? 'done' : gate === 'you' ? 'you' : 'idle'}
                />
                {lanes.map(
                    ({ project, used }, index) =>
                        used && (
                            <Gate
                                key={project}
                                x={stations.approve}
                                y={layout.lanes[index].y}
                                look={lookOf(
                                    trucks.filter(({ lane }) => lane === index),
                                    'approve',
                                )}
                            />
                        ),
                )}
                {robot !== null && <Robot {...robotAt(layout, robot)} />}
            </svg>
            {lanes.map(
                ({ project, used }, index) =>
                    used &&
                    (['build', 'checks'] as const).map((station) => (
                        <Sign
                            key={`${project}-${station}`}
                            x={stations[station]}
                            y={layout.lanes[index].y}
                            icon={station === 'build' ? 'build' : 'guard'}
                            look={lookOf(
                                trucks.filter(({ lane }) => lane === index),
                                station,
                            )}
                        />
                    )),
            )}
            {lanes.map(({ project, name, used }, index) => {
                const { y } = layout.lanes[index];
                return narrow ? (
                    <span
                        key={project}
                        className={`absolute truncate text-xs ${used ? 'font-medium' : 'text-muted'}`}
                        style={{ left: 72, right: 60, top: used ? y + 17 : y + 5 }}
                    >
                        {name}
                        {!used && ': no task here'}
                    </span>
                ) : (
                    <span key={project}>
                        <span
                            className={`absolute w-28 -translate-x-1/2 truncate text-center text-xs ${used ? 'font-medium' : 'text-muted'}`}
                            style={{ left: stations.project, top: y + 16 }}
                        >
                            {name}
                        </span>
                        {!used && (
                            <span className={label} style={{ left: stations.build - 20, top: y - 22 }}>
                                No task here
                            </span>
                        )}
                    </span>
                );
            })}
            <span
                className={label}
                style={
                    narrow ? { left: trunk.wish.x + 26, top: trunk.wish.y - 8 } : { left: 16, top: trunk.wish.y - 40 }
                }
            >
                The wish
            </span>
            <span
                className={label}
                style={
                    narrow
                        ? { left: trunk.yes.x + 54, top: trunk.yes.y - 8 }
                        : { left: trunk.yes.x, top: trunk.yes.y - 78 }
                }
            >
                <span className={narrow ? '' : 'block -translate-x-1/2'}>Your yes</span>
            </span>
            {firstUsed >= 0 &&
                // A phone has no room for the last one, and the names stand on the lanes there.
                headings.slice(0, narrow ? 3 : 4).map(([station, says]) => (
                    <span
                        key={station}
                        className={`${label} -translate-x-1/2`}
                        style={{ left: stations[station], top: narrow ? layout.lanes[firstUsed].y - 78 : 8 }}
                    >
                        {says}
                    </span>
                ))}
        </div>
    );
}

const isHome = (trucks: Truck[]) => trucks.length > 0 && trucks.every(({ stop }) => stop === 'project');

/** The agent stands before the house it looks at, or at the fork until it does. */
function robotAt(layout: Layout, robot: number | 'starts'): { x: number; y: number } {
    if (robot === 'starts') {
        const { yes } = layout.trunk;
        return layout.narrow ? { x: yes.x + 34, y: yes.y - 32 } : { x: yes.x + 52, y: yes.y - 6 };
    }
    return { x: layout.stations.project - 52, y: layout.lanes[robot].y - 4 };
}

const lookedAt: Record<Look, string> = {
    idle: 'border-rule text-muted',
    now: 'border-live text-live-deep',
    done: 'border-sign text-sign',
    you: 'border-amber bg-amber/20 text-ink',
    bad: 'border-stop text-stop',
};

/** A sign on a post beside the road. */
function Sign({ x, y, icon, look }: { x: number; y: number; icon: IconName; look: Look }) {
    return (
        <span
            className={`absolute flex size-8 -translate-x-1/2 items-center justify-center rounded-lg border-2 bg-white ${lookedAt[look]}`}
            style={{ left: x, top: y - 50 }}
        >
            <Icon name={look === 'bad' ? 'warning' : icon} className="size-4" />
            {look === 'now' && (
                <span className="absolute -inset-0.5 rounded-lg border-2 border-live opacity-40 motion-safe:animate-ping" />
            )}
        </span>
    );
}

const lights: Record<Look, string> = {
    idle: '#8f98dc',
    now: '#8f98dc',
    done: '#7fe0a8',
    you: '#f2b705',
    bad: '#ff8a80',
};

/** A gate that opens with a person's yes. `upright` is for a road that comes down the page. */
function Gate({ x, y, look, upright = false }: { x: number; y: number; look: Look; upright?: boolean }) {
    const open = look === 'done';
    return (
        <g transform={`translate(${x} ${y})${upright ? ' rotate(90)' : ''}`}>
            <rect x="-10" y="-42" width="20" height="26" rx="4" fill={open ? '#1b2cc1' : '#5b6178'} />
            <circle cy="-32" r="4.5" fill={lights[look]} className={look === 'you' ? 'map-blink' : ''} />
            <g
                className="map-arm"
                style={{ transform: open ? 'rotate(-98deg)' : 'rotate(0deg)', transformOrigin: '0px -18px' }}
            >
                <rect x="-2.5" y="-20" width="5" height="36" rx="2" fill="#f2b705" />
                <path d="M-2.5 -10 h5 M-2.5 0 h5 M-2.5 10 h5" stroke="#091540" strokeWidth="3.5" />
            </g>
        </g>
    );
}

/** A project, with its letters. It is filled once all its tasks are there. */
function House({
    x,
    y,
    mark,
    faint,
    arrived,
}: {
    x: number;
    y: number;
    mark: ReturnType<MarkOf>;
    faint: boolean;
    arrived: boolean;
}) {
    const color = mark?.color ?? '#4b5678';
    return (
        <g transform={`translate(${x} ${y})`} opacity={faint ? 0.5 : 1}>
            <path
                d="M-21 -10 L0 -28 L21 -10 V14 H-21 Z"
                fill={arrived ? color : '#fff'}
                stroke={color}
                strokeWidth="2.5"
                strokeLinejoin="round"
                className="transition-[fill] duration-500"
            />
            <text
                y="7"
                textAnchor="middle"
                fontSize="13"
                fontWeight="600"
                fill={arrived ? '#fff' : color}
                className="select-none"
            >
                {mark?.letters ?? '?'}
            </text>
            {arrived && (
                <g transform="translate(19 -22)">
                    <circle r="8.5" className="fill-amber" stroke="#fff" strokeWidth="2" />
                    <path
                        d="M-3.5 0.5l2.5 2.5 4.5-5"
                        fill="none"
                        className="stroke-ink"
                        strokeWidth="2"
                        strokeLinecap="round"
                    />
                </g>
            )}
        </g>
    );
}

/** The wish on its way to the first gate. The road it is on is the same for every lane. */
function WishTruck({ layout, at, lanes }: { layout: Layout; at: 'wish' | 'yes'; lanes: number }) {
    if (lanes === 0) return null;
    return (
        <g
            className="wish-moves"
            style={{
                offsetPath: `path("${layout.lanes[0].path}")`,
                offsetDistance: `${shareAt(layout, 0, at) * 100}%`,
            }}
        >
            <Body color="var(--color-sign)" says="?" turned={layout.narrow} />
        </g>
    );
}

function TaskTruck({
    truck,
    index,
    layout,
    trucks,
    color = '#4b5678',
}: {
    truck: Truck;
    index: number;
    layout: Layout;
    trucks: Truck[];
    color?: string;
}) {
    const { number, lane, stop, tone } = truck;
    // Those that stand at the same place queue up, the lowest number first.
    const before = trucks.filter((one) => one.lane === lane && one.stop === stop && one.number < number).length;
    return (
        <g
            className="wish-moves wish-leaves"
            style={
                {
                    offsetPath: `path("${layout.lanes[lane].path}")`,
                    offsetDistance: `${shareAt(layout, lane, stop, before) * 100}%`,
                    opacity: stop === 'project' ? 0 : 1,
                    '--from': `${shareAt(layout, lane, 'yes') * 100}%`,
                    '--after': `${index * 0.3}s`,
                } as CSSProperties
            }
        >
            {tone !== 'plain' && (
                <rect
                    x="-24"
                    y="-14"
                    width="48"
                    height="28"
                    rx="9"
                    fill="none"
                    strokeWidth="3"
                    className={tone === 'bad' ? 'stroke-stop' : 'map-blink stroke-amber'}
                />
            )}
            <Body color={tone === 'bad' ? '#b3261e' : color} says={String(number)} />
        </g>
    );
}

/** A truck from above, with what it stands for on its load. `turned` is for a road that comes down the page. */
function Body({ color, says, turned = false }: { color: string; says: string; turned?: boolean }) {
    return (
        <g>
            <rect x="-20" y="-10" width="27" height="20" rx="3" fill={color} stroke="#fff" strokeWidth="1.5" />
            <rect x="8" y="-8.5" width="12" height="17" rx="3.5" fill={color} stroke="#fff" strokeWidth="1.5" />
            <rect x="13" y="-6" width="3.5" height="12" rx="1" fill="#dfe7ff" />
            <text
                transform={`translate(-6.5 0)${turned ? ' rotate(-90)' : ''}`}
                y="4.5"
                textAnchor="middle"
                fontSize="13"
                fontWeight="600"
                fill="#fff"
            >
                {says}
            </text>
        </g>
    );
}

/** The agent that reads. It glides from one project to the next. */
function Robot({ x, y }: { x: number; y: number }) {
    return (
        <g className="map-glide" style={{ transform: `translate(${x}px, ${y}px)` }}>
            <g className="map-bob">
                <path d="M0 -15 v-7" className="stroke-sign" strokeWidth="2.5" />
                <circle cy="-23" r="3.5" className="fill-amber" />
                <rect
                    x="-14"
                    y="-16"
                    width="28"
                    height="23"
                    rx="7"
                    className="fill-sign"
                    stroke="#fff"
                    strokeWidth="2"
                />
                <circle cx="-5.5" cy="-5" r="3" fill="#fff" />
                <circle cx="5.5" cy="-5" r="3" fill="#fff" />
            </g>
        </g>
    );
}
