import { Link } from '@inertiajs/react';
import { type ReactNode, useEffect, useRef, useState } from 'react';

import { Icon } from '../icons';
import { ago } from '../progress';
import { AgentsMap } from './AgentsMap';
import { hostNames } from './LoopScene';
import { MapButton } from './RunMap';
import {
    Checker,
    Chip,
    Count,
    Floor,
    Label,
    Legend,
    type PacketKind,
    Packets,
    type PathState,
    Person,
    Platform,
    type Point,
    Ring,
    Robot,
    Room,
    Tile,
    Tower,
    Way,
} from './drawing';
import { agentShort } from './story';
import { type PlacedRun, type SystemMapData, type WaitingRef, MOST, doing } from './system';
import { agentLogos } from '../logos';

const spots = {
    sources: [-10.6, -1.2],
    agents: [-1.2, -10.6],
    hosts: [10.6, 1.2],
    you: [1.2, 10.6],
    checks: [8.3, -8.3],
    later: [-8.6, 8.6],
    tollgate: [0, 0],
} satisfies Record<string, Point>;

type Spot = keyof typeof spots;

const ways = {
    work: [
        [-7.5, -0.8],
        [-2.6, -0.2],
    ],
    start: [
        [0.3, 8.3],
        [-0.3, 2.9],
    ],
    send: [
        [-0.9, -2.7],
        [-1.7, -7.4],
    ],
    gate: [
        [-0.1, -7.2],
        [0.7, -2.7],
    ],
    check: [
        [2.5, -1.8],
        [6.3, -5.6],
    ],
    verdict: [
        [6.8, -4.6],
        [3, -0.8],
    ],
    ask: [
        [1, 2.9],
        [1.6, 8.2],
    ],
    ship: [
        [2.7, 0.3],
        [7.4, 0.9],
    ],
    later: [
        [-1.9, 2.6],
        [-6.3, 7],
    ],
    learn: [
        [-9.6, 5.9],
        [-10.7, 2.2],
    ],
} satisfies Record<string, [Point, Point]>;

type SystemWay = keyof typeof ways;

interface Step {
    name: string;
    at: Spot;
    /** Whether a person does it. Everything else Tollgate does by itself. */
    person: boolean;
    moving: [SystemWay, PacketKind][];
    title: string;
    text: (map: SystemMapData) => string;
    /** Where the runs of this step are, as the server places them. */
    here: PlacedRun['at'][];
    empty: string;
    /** Whether it can't happen yet, because nothing it needs is connected. */
    off?: (map: SystemMapData) => boolean;
}

const onlyFolders = (map: SystemMapData) => map.hosts.length > 0 && map.hosts.every((host) => host === 'local');

/** One change's way through everything Tollgate connects, from the work coming in to what it teaches. */
const everyStep: Step[] = [
    {
        name: 'Work comes in',
        at: 'sources',
        person: false,
        moving: [['work', 'ticket']],
        title: 'Work comes in',
        text: (map) =>
            map.sources.length > 0
                ? 'Tickets come from your trackers. Every hour Tollgate also reads your production signals and proposes a test, an alert or a runbook.'
                : 'Nothing is connected yet, so you write each task yourself. Connect a tracker, or Sentry, PagerDuty or Datadog, and work comes in by itself.',
        here: [],
        empty: 'No proposal waits.',
        off: (map) => map.sources.length === 0,
    },
    {
        name: 'Start',
        at: 'you',
        person: true,
        moving: [['start', 'note']],
        title: 'Someone starts the work',
        text: () => 'You choose the task and the agent that does it.',
        here: [],
        empty: 'Nothing waits to be started.',
    },
    {
        name: 'Prepare',
        at: 'tollgate',
        person: false,
        moving: [],
        title: 'Tollgate prepares the run',
        text: () => 'It seals the exact source, applies your rules, and sets aside what the run may spend.',
        here: ['sealed'],
        empty: 'No run is being prepared.',
    },
    {
        name: 'Agents work',
        at: 'agents',
        person: false,
        moving: [['send', 'copy']],
        title: 'The agents work, each on its own copy',
        text: () => 'Several can work at once on different tasks. None of them reaches your real code.',
        here: ['agent'],
        empty: 'No agent is at work.',
    },
    {
        name: 'Gate',
        at: 'tollgate',
        person: false,
        moving: [['gate', 'change']],
        title: 'The gate compares every file',
        text: () => 'A change to a protected file stops here, before anyone spends time on it.',
        here: ['scope'],
        empty: 'No change is at the gate.',
    },
    {
        name: 'Checks',
        at: 'checks',
        person: false,
        moving: [
            ['check', 'change'],
            ['verdict', 'result'],
        ],
        title: 'Your checks and the AI reviewers judge it',
        text: () => 'Your checks run in a clean room. AI reviewers can only ask for more care, never for less.',
        here: ['verified', 'reviewers'],
        empty: 'No checks are running.',
    },
    {
        name: 'Approve',
        at: 'you',
        person: true,
        moving: [['ask', 'result']],
        title: 'Someone approves the exact change',
        text: () => 'They approve it, send it back with notes, or decline it. Risky changes can need more people.',
        here: ['approved'],
        empty: 'No change waits for an approval.',
    },
    {
        name: 'Deliver',
        at: 'hosts',
        person: false,
        moving: [['ship', 'change']],
        title: 'It is delivered',
        text: (map) =>
            onlyFolders(map)
                ? 'Exactly what was approved waits for you as one command, which puts it on a branch in your folder.'
                : 'Exactly what was approved becomes a pull request on your code host, with signed evidence.',
        here: ['delivered'],
        empty: 'Nothing is on its way out.',
    },
    {
        name: 'Merge',
        at: 'hosts',
        person: true,
        moving: [],
        title: 'Someone merges it',
        text: (map) =>
            onlyFolders(map)
                ? 'You merge the branch in your folder yourself. Tollgate doesn’t hear of it.'
                : 'That happens on the code host. Tollgate asks there every 15 minutes.',
        here: ['merged'],
        empty: 'Nothing is open for review.',
    },
    {
        name: 'Learn',
        at: 'later',
        person: false,
        moving: [
            ['later', 'result'],
            ['learn', 'ticket'],
        ],
        title: 'Two weeks later, did it last?',
        text: (map) =>
            onlyFolders(map)
                ? 'Your projects are folders on this computer, where Tollgate can’t see a merge. For a project on GitHub or another code host, it looks whether each change was kept, changed or taken out again.'
                : 'Tollgate looks whether the change was kept, changed or taken out again. That feeds the scorecards.',
        here: ['audit'],
        empty: 'No merged change is waiting for its look back.',
        off: onlyFolders,
    },
];

const START = 1;
const AGENTS = 3;
const APPROVE = 6;

/** The steps as the rules set them: marked tickets may start by themselves, and failed checks be tried again. */
function stepsOf(map: SystemMapData): Step[] {
    return everyStep.map((step) => {
        if (step.name === 'Start' && map.autopilot.starts) {
            return {
                ...step,
                person: false,
                at: 'tollgate',
                title: 'Marked tickets start by themselves',
                text: () =>
                    'Tickets your team labelled start as runs, in the name of whoever switched it on. Ones written outside the team, or hiding text, wait for a person.',
            };
        }
        if (step.name === 'Checks' && map.autopilot.retries) {
            return {
                ...step,
                text: () =>
                    'Your checks run in a clean room, and AI reviewers can only ask for more care. When a check fails, the agent tries again, told what failed.',
            };
        }
        return step;
    });
}

/** How long each step shows while the map explains itself. */
const TOUR_MS = 4200;

export function many(count: number): string {
    return count >= MOST ? `${MOST}+` : `${count}`;
}

/** Everything Tollgate connects, and where every run is in it now. */
export function SystemMap({ map, waiting }: { map: SystemMapData; waiting: WaitingRef[] }) {
    const [view, setView] = useState<'system' | 'agents'>('system');
    return (
        <section
            aria-label="Live map"
            className="@container mb-6 overflow-hidden rounded-2xl border border-rule bg-white shadow-sm"
        >
            <header className="flex flex-wrap items-center justify-between gap-3 px-4 pt-4 sm:px-5">
                <h2 className="font-semibold">
                    {view === 'system' ? 'Everything working together' : 'Where your agents are now'}
                </h2>
                <div
                    className="flex rounded-lg border border-rule p-1 text-sm"
                    role="group"
                    aria-label="What the map shows"
                >
                    {(
                        [
                            ['system', 'Whole system'],
                            ['agents', 'My agents'],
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
            </header>
            {view === 'system' ? <System map={map} waiting={waiting} /> : <AgentsMap map={map} waiting={waiting} />}
        </section>
    );
}

function System({ map, waiting }: { map: SystemMapData; waiting: WaitingRef[] }) {
    const steps = stepsOf(map);
    const byPeople = steps.filter((step) => step.person).map((step) => step.name);
    const [picked, setPicked] = useState<number | null>(null);
    const [touring, setTouring] = useState(false);
    const [paused, setPaused] = useState(false);

    const proposals = waiting.filter((item) => item.kind === 'proposal');
    const runsAt = (step: Step) => map.runs.filter((run) => step.here.includes(run.at));
    const there = steps.map((step, index) =>
        index === 0 ? map.proposals : index === START ? proposals.length : runsAt(step).length,
    );
    // Without a pick, the map shows what waits for this person, or else where the work is.
    const forYou = waiting.some((item) => item.kind === 'change')
        ? APPROVE
        : waiting.some((item) => item.kind === 'own_computer' || item.kind === 'plan')
          ? AGENTS
          : proposals.length > 0
            ? START
            : null;
    const working = there.findIndex((count, index) => count > 0 && index > START && index !== steps.length - 1);
    const index = picked ?? forYou ?? (working === -1 ? 0 : working);
    const step = steps[index];

    useEffect(() => {
        if (!touring || paused) return;
        const timer = setTimeout(() => {
            if (index + 1 < steps.length) {
                setPicked(index + 1);
            } else {
                setTouring(false);
                setPicked(null);
            }
        }, TOUR_MS);
        return () => clearTimeout(timer);
    }, [touring, paused, index]);

    const pick = (to: number) => {
        setTouring(false);
        setPicked(to);
    };

    // What moves is what is under way, and the step being looked at.
    const moving = new Map<SystemWay, PacketKind>();
    steps.forEach((one, place) => {
        if (place === index || (there[place] > 0 && one.at !== 'you' && place !== steps.length - 1)) {
            for (const [way, kind] of one.moving) moving.set(way, kind);
        }
    });
    if (there[APPROVE] > 0) moving.set('ask', 'result');
    const looked = new Set(step.moving.map(([way]) => way));
    const pathOf = (way: SystemWay): PathState =>
        !moving.has(way) ? 'idle' : looked.has(way) && step.person ? 'you' : 'on';

    const tone = step.person ? 'you' : 'now';
    const lit = (spot: Spot) => (step.at === spot ? tone : undefined);
    const badge = (spot: Spot) => {
        const there = steps.filter((one) => one.at === spot);
        if (there.some((one) => one.person)) return 'person';
        return there.every((one) => one.off?.(map)) ? undefined : 'self';
    };
    const off = step.off?.(map) ?? false;
    const atWork = map.runs.filter((run) => run.at === 'agent' && !run.unopened).length;
    const youWait = waiting.length > 0;
    const robots: { agent: string; by: Point }[] = (
        [
            [0, 34],
            [-50, 6],
            [50, 6],
        ] as Point[]
    )
        .slice(0, Math.max(1, map.agents.length))
        .map((by, place) => ({ agent: map.agents[place] ?? '', by: map.agents.length < 2 ? [0, 12] : by }));
    // The ones at the back are drawn first.
    robots.sort((a, b) => a.by[1] - b.by[1]);
    const countAt = (spot: Spot) =>
        steps.reduce((sum, one, place) => (one.at === spot && place !== START ? sum + there[place] : sum), 0);

    return (
        <>
            <div className="grid @4xl:grid-cols-[minmax(0,1fr)_19rem]">
                <div className="min-w-0">
                    <ul className="flex flex-wrap gap-2 px-4 pt-3 pb-2 sm:px-5 sm:pb-0">
                        <Chip label="Runs by itself">
                            {steps.filter((one) => !one.person && !one.off?.(map)).length} of {steps.length} steps
                        </Chip>
                        <Chip label="Needs a person" tone="you">
                            {byPeople.join(', ')}
                        </Chip>
                        <Chip label="Working now">{atWork === 1 ? '1 agent' : `${many(atWork)} agents`}</Chip>
                    </ul>
                    <Floor label={`${step.title}. ${step.text(map)}`} focus={spots[step.at]} paused={paused}>
                        {(['sources', 'agents', 'hosts'] as const).map((spot) => (
                            <Room key={spot} at={spots[spot]} size={2.7} tone={lit(spot)} />
                        ))}
                        {(Object.keys(ways) as SystemWay[]).map((way) => (
                            <Way key={way} from={ways[way][0]} to={ways[way][1]} state={pathOf(way)} />
                        ))}
                        <Ring at={spots[step.at]} tone={tone} wide />

                        <Sources sources={map.sources} />
                        <Label at={spots.sources} dy={72} tone={lit('sources')} badge={badge('sources')}>
                            Where work comes from
                        </Label>

                        {robots.map(({ agent, by }) => (
                            <g key={agent}>
                                <Robot at={spots.agents} by={by} scale={0.78} mood={atWork > 0 ? 'work' : 'rest'} />
                                {agentLogos[agent] && (
                                    <Tile
                                        at={spots.agents}
                                        by={[by[0] + 24, by[1] - 8]}
                                        service={agentLogos[agent]}
                                        size={13}
                                    />
                                )}
                            </g>
                        ))}
                        <Label at={spots.agents} dy={72} tone={lit('agents')} badge={badge('agents')}>
                            {map.agents.length === 1 ? agentShort(map.agents[0]) : 'Your agents'}
                        </Label>

                        <Checker at={spots.checks} state={there[5] > 0 ? 'busy' : lit('checks') ? 'passed' : 'off'} />
                        <Label at={spots.checks} dy={36} tone={lit('checks')} badge={badge('checks')}>
                            Your checks
                        </Label>

                        <Platform at={spots.later} sign="calendar" lit={!!lit('later')} />
                        <Label at={spots.later} dy={34} tone={lit('later')} badge={badge('later')}>
                            Two weeks later
                        </Label>

                        <Hosts hosts={map.hosts} />
                        <Label at={spots.hosts} dy={72} tone={lit('hosts')} badge={badge('hosts')}>
                            {map.hosts.length === 1 ? hostNames[map.hosts[0]] : 'Where your code lives'}
                        </Label>

                        <Person at={spots.you} waitedFor={youWait} />
                        <Label at={spots.you} dy={26} tone={lit('you')} badge="person">
                            You
                        </Label>

                        <Tower at={spots.tollgate} />
                        <Label at={spots.tollgate} dy={46} tone={lit('tollgate')} badge="self">
                            Tollgate
                        </Label>

                        {[...moving].map(([way, kind]) => (
                            <Packets key={way} from={ways[way][0]} to={ways[way][1]} kind={kind} />
                        ))}
                        {(
                            [
                                ['sources', -72, -30],
                                ['agents', -86, -70],
                                ['checks', 58, -74],
                                ['hosts', -72, -30],
                                ['you', 50, -76],
                                ['later', -46, -46],
                                ['tollgate', -46, -88],
                            ] as [Spot, number, number][]
                        ).map(([spot, dx, dy]) => {
                            const value = countAt(spot);
                            return value > 0 ? (
                                <Count
                                    key={spot}
                                    at={spots[spot]}
                                    dx={dx}
                                    dy={dy}
                                    value={value}
                                    tone={spot === 'you' ? 'you' : 'now'}
                                />
                            ) : null;
                        })}
                    </Floor>
                    <div className="flex flex-wrap items-center justify-between gap-3 px-4 pt-3 pb-4 sm:px-5 sm:pt-0">
                        <Legend kinds={['ticket', 'copy', 'change', 'result']} />
                        <div className="ml-auto flex gap-2">
                            <MapButton
                                icon="runs"
                                onClick={() => {
                                    setPaused(false);
                                    setPicked(0);
                                    setTouring(true);
                                }}
                            >
                                Show me how it works
                            </MapButton>
                            <MapButton pressed={paused} onClick={() => setPaused(!paused)}>
                                {paused ? 'Move' : 'Pause'}
                            </MapButton>
                        </div>
                    </div>
                </div>
                <div className="flex flex-col border-t border-rule p-4 sm:p-5 @4xl:border-t-0 @4xl:border-l">
                    <div className="flex items-center justify-between gap-3 text-xs text-muted">
                        <span>
                            Step {index + 1} of {steps.length}
                        </span>
                        <span
                            className={`rounded-full px-2.5 py-0.5 font-semibold ${
                                step.person ? 'bg-amber text-ink' : off ? 'bg-paper text-ink' : 'bg-tint text-sign'
                            }`}
                        >
                            {step.person ? 'Needs a person' : off ? 'Not connected yet' : 'Runs by itself'}
                        </span>
                    </div>
                    <div aria-live="polite">
                        <h3 className="mt-2 text-lg leading-snug font-semibold">{step.title}</h3>
                        <p className="mt-1.5 text-sm">{step.text(map)}</p>
                    </div>
                    <Here
                        step={step}
                        index={index}
                        runs={runsAt(step)}
                        off={off}
                        waiting={waiting}
                        proposals={index === 0 ? map.proposals : proposals.length}
                    />
                    <div className="mt-auto flex gap-2 pt-4">
                        <button
                            type="button"
                            onClick={() => pick((index + steps.length - 1) % steps.length)}
                            className="flex h-10 items-center rounded-lg border border-rule px-3 text-sm hover:border-sign hover:text-sign"
                        >
                            ← Back
                        </button>
                        <button
                            type="button"
                            onClick={() => pick((index + 1) % steps.length)}
                            className="flex h-10 flex-1 items-center justify-center rounded-lg border border-rule px-3 text-sm font-medium hover:border-sign hover:text-sign"
                        >
                            Next: {steps[(index + 1) % steps.length].name}
                        </button>
                    </div>
                </div>
            </div>
            <Rail
                steps={steps}
                there={there}
                off={steps.map((one) => one.off?.(map) ?? false)}
                index={index}
                pick={pick}
            />
        </>
    );
}

/** The ten steps in a row, with who does each and how many runs are there now. */
function Rail({
    steps,
    there,
    off,
    index,
    pick,
}: {
    steps: Step[];
    there: number[];
    off: boolean[];
    index: number;
    pick: (to: number) => void;
}) {
    const row = useRef<HTMLDivElement>(null);
    // On a narrow screen the row is wider than the page: keep the step in the middle of it.
    useEffect(() => {
        const box = row.current;
        const step = box?.querySelectorAll('li')[index];
        if (box && step) box.scrollTo({ left: step.offsetLeft - (box.clientWidth - step.offsetWidth) / 2 });
    }, [index]);
    return (
        <div ref={row} className="relative overflow-x-auto scroll-smooth border-t border-rule px-2 py-4 sm:px-4">
            <ol className="flex min-w-[42rem]">
                {steps.map((step, place) => (
                    <li key={step.name} className="relative flex-1">
                        {place > 0 && (
                            <span
                                className="absolute top-3.5 right-1/2 h-0.5 w-full -translate-y-1/2 bg-rule"
                                aria-hidden="true"
                            />
                        )}
                        <button
                            type="button"
                            onClick={() => pick(place)}
                            aria-pressed={place === index}
                            className="group flex w-full flex-col items-center text-center"
                        >
                            <span
                                className={`relative z-10 flex size-7 items-center justify-center rounded-full border-2 text-sm font-semibold ${
                                    step.person
                                        ? there[place] > 0
                                            ? 'border-amber bg-amber text-ink'
                                            : 'border-amber bg-white text-ink'
                                        : there[place] > 0
                                          ? 'border-sign bg-sign text-white'
                                          : 'border-rule bg-white text-muted'
                                } ${place === index ? 'ring-4 ring-live/30' : ''}`}
                            >
                                {place + 1}
                            </span>
                            <span
                                className={`mt-2 px-0.5 text-xs font-medium group-hover:text-sign ${place === index ? 'text-sign' : ''}`}
                            >
                                {step.name}
                            </span>
                            <span className={`text-xs ${step.person ? 'text-ink' : 'text-muted'}`}>
                                {there[place] > 0 ? (
                                    <b className="font-semibold tabular-nums">{many(there[place])} here now</b>
                                ) : step.person ? (
                                    'a person'
                                ) : off[place] ? (
                                    'not connected'
                                ) : (
                                    'by itself'
                                )}
                            </span>
                        </button>
                    </li>
                ))}
            </ol>
        </div>
    );
}

/** What is at the step now, each a link to its own page. */
function Here({
    step,
    index,
    off,
    runs,
    waiting,
    proposals,
}: {
    step: Step;
    index: number;
    off: boolean;
    runs: PlacedRun[];
    waiting: WaitingRef[];
    proposals: number;
}) {
    if (off && index === 0 && proposals === 0) {
        return (
            <Link
                href="/integrations"
                className="mt-4 flex items-center gap-2 rounded-lg bg-tint px-3 py-2.5 text-sm font-medium text-sign hover:bg-live/30"
            >
                <Icon name="integrations" className="size-4 shrink-0" />
                <span className="flex-1">Connect a system</span>
                <Icon name="arrow" className="size-4 shrink-0" />
            </Link>
        );
    }
    if (index <= START) {
        return proposals > 0 ? (
            <Link
                href="/improvements"
                className="mt-4 flex items-center gap-2 rounded-lg bg-amber/15 px-3 py-2.5 text-sm font-medium hover:bg-amber/25"
            >
                <Icon name="proposals" className="size-4 shrink-0" />
                <span className="flex-1">{proposals === 1 ? '1 proposal waits' : `${proposals} proposals wait`}</span>
                <Icon name="arrow" className="size-4 shrink-0" />
            </Link>
        ) : (
            <Quiet>{step.empty}</Quiet>
        );
    }
    // What an unconnected step would need is already said above.
    if (runs.length === 0) return off ? null : <Quiet>{step.empty}</Quiet>;
    return (
        <>
            <h4 className="mt-4 text-xs text-muted">Here now</h4>
            <ul className="mt-1 -mx-2">
                {runs.slice(0, 4).map((run) => {
                    const yours = waiting.some(
                        (item) =>
                            item.id === run.id &&
                            item.kind !== 'proposal' &&
                            item.kind !== 'rules' &&
                            item.kind !== 'ticket',
                    );
                    return (
                        <li key={run.id}>
                            <Link
                                href={`/runs/${run.id}`}
                                className={`block rounded-lg px-2 py-1.5 text-sm hover:bg-paper ${yours ? 'bg-amber/15' : ''}`}
                            >
                                <span className="block truncate font-medium">{run.title}</span>
                                <span className="block truncate text-xs text-muted">
                                    #{run.id} · {doing(run, yours)} · {ago(run.since)}
                                </span>
                            </Link>
                        </li>
                    );
                })}
            </ul>
            {runs.length > 4 && (
                <Link href="/runs" className="mt-1 text-sm text-sign underline-offset-2 hover:underline">
                    {many(runs.length - 4)} more on the Runs page
                </Link>
            )}
        </>
    );
}

function Quiet({ children }: { children: ReactNode }) {
    return <p className="mt-4 rounded-lg bg-paper px-3 py-2.5 text-sm text-muted">{children}</p>;
}

/** Up to seven tiles in two rows and a bit, as many as are connected. */
function Sources({ sources }: { sources: string[] }) {
    const at: Point[] = [
        [-57, -4],
        [-14, -28],
        [29, -52],
        [-29, 22],
        [14, -2],
        [57, -26],
        [0, 42],
    ];
    if (sources.length === 0) return <Platform at={[spots.sources[0], spots.sources[1]]} sign="folder" />;
    if (sources.length === 1) return <Tile at={spots.sources} by={[0, -4]} service={sources[0]} size={24} />;
    // A few stand in the middle of the room.
    const few = sources.length <= 4 ? [at[1], at[4], at[3], at[6]] : at;
    return sources.map((source, index) => <Tile key={source} at={spots.sources} by={few[index]} service={source} />);
}

function Hosts({ hosts }: { hosts: string[] }) {
    const online = hosts.filter((host) => host !== 'local');
    if (online.length === 0) return <Platform at={spots.hosts} sign="folder" />;
    const at: Point[] =
        online.length === 1
            ? [[0, 0]]
            : [
                  [-24, -20],
                  [24, -20],
                  [-24, 24],
                  [24, 24],
              ];
    return online.map((host, index) => (
        <Tile key={host} at={spots.hosts} by={at[index]} service={host} size={online.length === 1 ? 24 : 20} />
    ));
}
