import { Link, usePage, usePoll } from '@inertiajs/react';
import { type ReactNode, useEffect, useState } from 'react';

import Layout from '../components/Layout';
import GuideCard from '../components/guide';
import { PutBack, type PutBackState } from '../components/exports/PutBack';
import { Icon, type IconName } from '../components/icons';
import { Logo, agentLogos } from '../components/logos';
import { SystemMap } from '../components/map/SystemMap';
import type { SystemMapData } from '../components/map/system';
import { Dot, StatTile } from '../components/overview';
import { type RunGroup, StepStrip, ago, groups, whereItIs } from '../components/progress';
import { type HomeData, Overview, type OverviewCard, ProjectHeading, ProjectHome } from '../components/projects/Home';
import { ProjectName } from '../components/projects/Mark';
import { Elsewhere } from '../components/projects/Switcher';
import { useChoice } from '../components/projects/choice';
import { agentLabels } from '../components/rules/summary';
import { UsageBar, tokens } from '../components/tokens';
import type { Provider, Risk, RunStatus, RunStep, SharedProps } from '../types';

interface Waiting {
    kind:
        | 'change'
        | 'plan'
        | 'own_computer'
        | 'rules'
        | 'proposal'
        | 'ticket'
        | 'lessons'
        | 'person'
        | 'link'
        | 'code'
        | 'route'
        | 'backup';
    id: number;
    title: string;
    /** The project it is about, or the organization whose rules they are. */
    place: string;
    project: number | null;
    tier: Risk['tier'] | null;
    since: string;
}

interface Shown {
    id: number;
    title: string;
    project: string;
    project_id: number;
    agent: string;
    status: RunStatus;
    attempt: number;
    created_at: string;
    updated_at: string;
}

type Running = Shown & { steps: RunStep[] };

type Delivered = Shown & {
    provider: Provider | null;
    url: string | null;
    number: number | null;
    outcome: 'merged' | 'closed' | 'updated' | null;
};

/** Runs that ended in the quarter hour from `at`. */
interface Quarter {
    at: string;
    done: number;
    stopped: number;
}

interface Usage {
    claude: {
        week_used_percent: number | null;
        week_limit_percent: number | null;
        week_resets_at: string | null;
        five_hour_used_percent: number | null;
        five_hour_limit_percent: number | null;
        five_hour_resets_at: string | null;
    } | null;
    chatgpt: { week_used: number; weekly_token_limit: number | null } | null;
    budgets: { organization: string; spent_cents: number; reserved_cents: number; limit_cents: number | null }[];
}

interface Props {
    /** The backup this Tollgate was put back from, while it waits to go on. */
    putBack: PutBackState | null;
    waiting: { for_you: Waiting[]; for_others: number; more: number[] };
    /** Every project, while none is chosen. */
    overview: OverviewCard[];
    /** The chosen project. */
    home: HomeData | null;
    map: SystemMapData;
    counts: Record<'in_progress' | 'awaiting_approval' | 'done_this_week' | 'stopped_this_week', number>;
    running: Running[];
    delivered: Delivered[];
    history: Quarter[];
    usage: Usage;
    /** The organization this person may add a project to here, if there is one. */
    addProject: number | null;
    canStart: boolean;
}

const tiles: { group: RunGroup; count: keyof Props['counts']; note: string }[] = [
    { group: 'awaiting_approval', count: 'awaiting_approval', note: 'Each needs a person’s yes' },
    { group: 'in_progress', count: 'in_progress', note: 'Queued, at work or on the way out' },
    { group: 'done', count: 'done_this_week', note: 'Delivered or finished this week' },
    { group: 'stopped', count: 'stopped_this_week', note: 'By a rule, a check or a person this week' },
];

/** How often the page refreshes while a run is under way. */
const REFRESH_MS = 4000;

const many = (count: number, one: string, more: string) => (count === 1 ? `1 ${one}` : `${count} ${more}`);

function greeting() {
    const hour = new Date().getHours();
    return hour < 5 || hour >= 18 ? 'Good evening' : hour < 12 ? 'Good morning' : 'Good afternoon';
}

export default function Dashboard(props: Props) {
    const { putBack, waiting, overview, home, counts, map, running, delivered, history, usage } = props;
    const { addProject, canStart } = props;
    const { auth, guide, helper } = usePage<SharedProps>().props;
    const live = counts.in_progress > 0;
    const { start, stop } = usePoll(
        REFRESH_MS,
        {
            only: [
                'waiting',
                'overview',
                'counts',
                'map',
                'running',
                'delivered',
                'history',
                'usage',
                'guide',
                'choice',
            ],
        },
        { autoStart: false },
    );
    useEffect(() => {
        if (live) start();
        else stop();
        return stop;
    }, [live, start, stop]);

    const { to } = useChoice();
    const yours = waiting.for_you.length;
    // Until something ran, the way to the first run is the whole page.
    const begun = history.length > 0 || yours > 0 || live || waiting.for_others > 0 || delivered.length > 0;
    return (
        <Layout title="Dashboard">
            <div className="@container">
                <div className="mb-6 flex flex-wrap items-center justify-between gap-4">
                    <div className="min-w-0">
                        {home ? (
                            <ProjectHeading home={home} />
                        ) : (
                            <h1 className="text-2xl font-semibold">
                                {greeting()}
                                {auth.user && `, ${auth.user.name.split(' ')[0]}`}
                            </h1>
                        )}
                        <p className="mt-1 flex items-center gap-2 text-sm text-muted">
                            {live && <Dot color="bg-live" pulse size="size-2" />}
                            {guide && !begun ? (
                                <>{many(guide.of - guide.done, 'step', 'steps')} to your first approved change.</>
                            ) : (
                                <span>
                                    {yours > 0 && waiting.more.length > 0 && 'At least '}
                                    {yours > 0 ? (
                                        <a href="#waiting" className="text-sign underline-offset-2 hover:underline">
                                            {many(yours, 'thing waits', 'things wait')} for you
                                        </a>
                                    ) : (
                                        'Nothing waits for you'
                                    )}
                                    {home && ' here'}
                                    {live && `, and ${many(counts.in_progress, 'run is', 'runs are')} under way`}.
                                </span>
                            )}
                        </p>
                    </div>
                    <div className="flex flex-wrap gap-2">
                        {!home && addProject !== null && (canStart || !guide) && (
                            <Link
                                href={`/organizations/${addProject}/projects/create`}
                                className="flex items-center gap-1.5 rounded-lg border border-rule bg-white px-4 py-2 text-sm font-medium shadow-sm hover:border-sign hover:text-sign"
                            >
                                <Icon name="folder" />
                                Add a project
                            </Link>
                        )}
                        {canStart && (
                            <Link
                                href="/runs/create"
                                className="flex items-center gap-1.5 rounded-lg bg-sign px-4 py-2 text-sm font-medium text-white shadow-sm hover:bg-sign-deep"
                            >
                                <Icon name="plus" />
                                Start a run
                            </Link>
                        )}
                    </div>
                </div>

                {putBack && <PutBack state={putBack} />}
                <Elsewhere />

                {guide && <GuideCard guide={guide} helper={helper !== null} />}

                {(begun || !guide) && (
                    <>
                        {home && <ProjectHome home={home} />}
                        {overview.length > 0 && <OfNoProject waiting={waiting.for_you} />}
                        <Overview cards={overview} />
                        <div className="mb-6 grid grid-cols-2 gap-3 @3xl:grid-cols-4">
                            {tiles.map((tile) => {
                                const group = groups.find((g) => g.key === tile.group)!;
                                return (
                                    <StatTile
                                        key={tile.group}
                                        icon={group.icon}
                                        color={group.dot}
                                        label={group.label}
                                        value={counts[tile.count]}
                                        note={tile.note}
                                        href={to(`/runs?show=${tile.group}`)}
                                    />
                                );
                            })}
                        </div>
                        <SystemMap map={map} waiting={waiting.for_you} />
                        <div className="grid items-start gap-6 @3xl:grid-cols-[minmax(0,1.6fr)_minmax(0,1fr)]">
                            <div className="grid gap-6">
                                <div id="waiting" className="scroll-mt-24">
                                    <ForYou waiting={waiting} />
                                </div>
                                <UnderWay running={running} total={counts.in_progress} canStart={canStart} />
                            </div>
                            <div className="grid gap-6">
                                <TwoWeeks history={history} />
                                <Lately delivered={delivered} />
                                <Used usage={usage} />
                            </div>
                        </div>
                    </>
                )}
            </div>
        </Layout>
    );
}

function Card({ title, aside, children }: { title: string; aside?: ReactNode; children: ReactNode }) {
    return (
        <section aria-label={title} className="overflow-hidden rounded-2xl border border-rule bg-white shadow-sm">
            <header className="flex items-center justify-between gap-3 px-5 pt-4 pb-3">
                <h2 className="font-semibold">{title}</h2>
                {aside}
            </header>
            {children}
        </section>
    );
}

function Nothing({ icon, children }: { icon: IconName; children: ReactNode }) {
    return (
        <div className="flex items-center gap-3 px-5 pt-1 pb-5 text-sm text-muted">
            <span
                className="flex size-9 shrink-0 items-center justify-center rounded-full bg-paper text-sign"
                aria-hidden="true"
            >
                <Icon name={icon} className="size-5" />
            </span>
            <div>{children}</div>
        </div>
    );
}

const kinds: Record<Waiting['kind'], { icon: IconName; says: string; action: string; href: (id: number) => string }> = {
    change: { icon: 'check', says: 'Change to approve', action: 'Review', href: (id) => `/runs/${id}` },
    plan: { icon: 'team', says: 'Plan to start', action: 'Read it', href: (id) => `/runs/${id}` },
    own_computer: {
        icon: 'terminal',
        says: 'Waits for your Claude Code',
        action: 'Open',
        href: (id) => `/runs/${id}`,
    },
    rules: { icon: 'rules', says: 'Rules to approve', action: 'Read', href: (id) => `/rule-versions/${id}` },
    proposal: { icon: 'proposals', says: 'Proposal', action: 'Decide', href: (id) => `/improvements/${id}` },
    ticket: { icon: 'ticket', says: 'Marked ticket', action: 'Read it', href: () => '/autopilot' },
    lessons: { icon: 'lessons', says: 'Learned on a run', action: 'Decide', href: () => '/lessons' },
    person: { icon: 'people', says: 'Someone to let in or give a role', action: 'Decide', href: () => '/people' },
    link: { icon: 'chain', says: 'Agreed to: send them their link', action: 'Make it', href: () => '/people' },
    code: { icon: 'key', says: 'Your new role: enter the code', action: 'Enter it', href: () => '/people' },
    route: { icon: 'models', says: 'A model’s new address or key', action: 'Decide', href: () => '/routes' },
    backup: { icon: 'warning', says: 'Backups have stopped', action: 'Look', href: () => '/exports' },
};

/** What waits and is on no project's card, such as people, models and the organization's rules. */
function OfNoProject({ waiting }: { waiting: Waiting[] }) {
    const items = waiting.filter((item) => item.project === null);
    if (items.length === 0) return null;
    return (
        <ul className="mb-3 grid gap-3 @lg:grid-cols-2 @4xl:grid-cols-3" aria-label="For the whole organization">
            {items.map((item) => {
                const kind = kinds[item.kind];
                return (
                    <li key={`${item.kind}-${item.id}`} className="min-w-0">
                        <Link
                            href={kind.href(item.id)}
                            className="flex h-full items-center gap-3 rounded-2xl border border-amber bg-white p-4 shadow-sm transition hover:border-sign hover:shadow"
                        >
                            <span
                                className="flex size-9 shrink-0 items-center justify-center rounded-full bg-amber/25"
                                aria-hidden="true"
                            >
                                <Icon name={kind.icon} className="size-4.5" />
                            </span>
                            <span className="min-w-0 flex-1">
                                <span className="line-clamp-2 text-sm font-medium break-words">{item.title}</span>
                                <span className="mt-0.5 block text-xs text-muted">{kind.says}</span>
                            </span>
                            <Icon name="arrow" className="size-4 shrink-0 text-sign" />
                        </Link>
                    </li>
                );
            })}
        </ul>
    );
}

const tierStyles: Record<Risk['tier'], string> = {
    low: 'bg-sign/10 text-sign-deep',
    medium: 'bg-amber/20 text-ink',
    high: 'bg-stop/10 text-stop',
};

/** How many of a list show before the rest is asked for. */
const FIRST = 5;

/** What this person can act on now. */
function ForYou({ waiting }: { waiting: Props['waiting'] }) {
    const { to } = useChoice();
    const [all, setAll] = useState(false);
    const shown = all ? waiting.for_you : waiting.for_you.slice(0, FIRST);
    const others = waiting.for_others > 0 && (
        <Link href={to('/runs?show=awaiting_approval')} className="text-sign underline-offset-2 hover:underline">
            {many(waiting.for_others, 'change waits', 'changes wait')} for someone else
        </Link>
    );
    return (
        <Card
            title="Waiting for you"
            aside={
                waiting.for_you.length > 0 && (
                    <span className="rounded-full bg-amber px-2.5 py-0.5 text-xs font-semibold tabular-nums">
                        {waiting.for_you.length}
                        {waiting.more.length > 0 && '+'}
                    </span>
                )
            }
        >
            {waiting.for_you.length === 0 ? (
                <Nothing icon="check">
                    <p>You’re all caught up.</p>
                    {others}
                </Nothing>
            ) : (
                <>
                    <ul className="divide-y divide-rule border-t border-rule">
                        {shown.map((item) => {
                            const kind = kinds[item.kind];
                            return (
                                <li key={`${item.kind}-${item.id}`}>
                                    <Link
                                        href={kind.href(item.id)}
                                        className="flex items-center gap-3 px-5 py-3.5 hover:bg-paper/60"
                                    >
                                        <span
                                            className="flex size-9 shrink-0 items-center justify-center rounded-full bg-amber/25"
                                            aria-hidden="true"
                                        >
                                            <Icon name={kind.icon} className="size-4.5" />
                                        </span>
                                        <span className="min-w-0 flex-1">
                                            <span className="line-clamp-2 text-sm font-medium break-words">
                                                {item.title}
                                            </span>
                                            <span className="mt-0.5 flex flex-wrap items-center gap-x-1.5 gap-y-1 text-xs text-muted">
                                                {item.project === null ? (
                                                    <span>{item.place}</span>
                                                ) : (
                                                    <ProjectName id={item.project} name={item.place} />
                                                )}
                                                ·<span>{kind.says}</span>·<span>{ago(item.since)}</span>
                                                {item.tier && (
                                                    <span
                                                        className={`rounded px-1.5 py-0.5 font-medium ${tierStyles[item.tier]}`}
                                                    >
                                                        {item.tier} risk
                                                    </span>
                                                )}
                                            </span>
                                        </span>
                                        <span className="flex shrink-0 items-center gap-1 text-sm font-medium text-sign">
                                            {kind.action}
                                            <Icon name="arrow" className="size-4" />
                                        </span>
                                    </Link>
                                </li>
                            );
                        })}
                    </ul>
                    {(waiting.for_you.length > FIRST || others) && (
                        <footer className="flex flex-wrap justify-between gap-2 border-t border-rule px-5 py-3 text-sm">
                            {waiting.for_you.length > FIRST && (
                                <button
                                    type="button"
                                    onClick={() => setAll(!all)}
                                    className="font-medium text-sign underline-offset-2 hover:underline"
                                >
                                    {all ? 'Show fewer' : `Show all ${waiting.for_you.length}`}
                                </button>
                            )}
                            {others}
                        </footer>
                    )}
                </>
            )}
        </Card>
    );
}

function AgentMark({ agent }: { agent: string }) {
    return agentLogos[agent] ? (
        <Logo service={agentLogos[agent]} name={agentLabels[agent] ?? agent} size="size-9" />
    ) : (
        <span className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-paper text-muted">
            <Icon name="terminal" className="size-4.5" />
            <span className="sr-only">{agentLabels[agent] ?? agent}</span>
        </span>
    );
}

/** The runs that need nobody now, each with how far it has got. */
function UnderWay({ running, total, canStart }: { running: Running[]; total: number; canStart: boolean }) {
    const { to } = useChoice();
    return (
        <Card
            title="Under way"
            aside={
                total > 0 && (
                    <span className="flex items-center gap-1.5 rounded-full bg-live/15 px-2.5 py-0.5 text-xs font-medium text-live-deep">
                        <Dot color="bg-live" pulse size="size-2" />
                        Live
                    </span>
                )
            }
        >
            {running.length === 0 ? (
                <Nothing icon="runs">
                    <p>No agent is at work.</p>
                    {canStart && (
                        <Link href="/runs/create" className="text-sign underline-offset-2 hover:underline">
                            Give one a task
                        </Link>
                    )}
                </Nothing>
            ) : (
                <>
                    <ul className="divide-y divide-rule border-t border-rule">
                        {running.map((run) => (
                            <li key={run.id}>
                                <Link
                                    href={`/runs/${run.id}`}
                                    className="flex items-center gap-3 px-5 py-3.5 hover:bg-paper/60"
                                >
                                    <AgentMark agent={run.agent} />
                                    <span className="min-w-0 flex-1">
                                        <span className="block truncate text-sm font-medium">{run.title}</span>
                                        <span className="mt-0.5 block truncate text-xs text-muted">
                                            <ProjectName id={run.project_id} name={run.project} /> · #{run.id}
                                            {run.attempt > 1 && ` · attempt ${run.attempt}`} · {ago(run.created_at)}
                                        </span>
                                        <span className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-1">
                                            <StepStrip steps={run.steps} />
                                            <span className="text-xs font-medium">{whereItIs(run, run.steps)}</span>
                                        </span>
                                    </span>
                                </Link>
                            </li>
                        ))}
                    </ul>
                    {total > running.length && (
                        <footer className="border-t border-rule px-5 py-3 text-sm">
                            <Link
                                href={to('/runs?show=in_progress')}
                                className="font-medium text-sign underline-offset-2 hover:underline"
                            >
                                All {total} runs under way
                            </Link>
                        </footer>
                    )}
                </>
            )}
        </Card>
    );
}

interface Day {
    date: Date;
    done: number;
    stopped: number;
}

const DAYS = 14;

/** The last two weeks as this person's own calendar has them, oldest day first. */
function byDay(history: Quarter[]): Day[] {
    const now = new Date();
    const days = Array.from({ length: DAYS }, (_, index) => ({
        date: new Date(now.getFullYear(), now.getMonth(), now.getDate() - (DAYS - 1 - index)),
        done: 0,
        stopped: 0,
    }));
    const places = new Map(days.map((day) => [day.date.toDateString(), day]));
    for (const quarter of history) {
        const day = places.get(new Date(quarter.at).toDateString());
        if (!day) continue;
        day.done += quarter.done;
        day.stopped += quarter.stopped;
    }
    return days;
}

/** What each of the last two weeks' days ended with. */
function TwoWeeks({ history }: { history: Quarter[] }) {
    const [picked, setPicked] = useState<number | null>(null);
    const days = byDay(history);
    const most = Math.max(...days.map((day) => day.done + day.stopped), 1);
    const done = days.reduce((sum, day) => sum + day.done, 0);
    const stopped = days.reduce((sum, day) => sum + day.stopped, 0);
    const name = (day: Day) =>
        day === days[DAYS - 1]
            ? 'Today'
            : day.date.toLocaleDateString([], { weekday: 'short', day: 'numeric', month: 'short' });
    const says = (day: Day) => `${name(day)}: ${day.done} done, ${day.stopped} stopped`;
    return (
        <Card title="Last two weeks">
            <div className="px-5 pb-5">
                <p className="h-5 text-sm text-muted" aria-live="polite">
                    {picked !== null
                        ? says(days[picked])
                        : done + stopped === 0
                          ? 'No run has ended yet'
                          : 'Runs that ended each day'}
                </p>
                <ul className="mt-3 flex h-28 items-end gap-1" onMouseLeave={() => setPicked(null)}>
                    {days.map((day, index) => {
                        const height = (value: number) => ({ height: `${(value / most) * 100}%` });
                        const quiet = day.done + day.stopped === 0;
                        return (
                            <li key={day.date.toISOString()} className="h-full flex-1">
                                <button
                                    type="button"
                                    onMouseEnter={() => setPicked(index)}
                                    onFocus={() => setPicked(index)}
                                    onBlur={() => setPicked(null)}
                                    onClick={() => setPicked(index)}
                                    aria-label={says(day)}
                                    className={`flex h-full w-full flex-col items-center gap-1 rounded ${picked === index ? 'bg-paper' : ''}`}
                                >
                                    <span className="flex w-full max-w-5 flex-1 flex-col justify-end gap-0.5">
                                        {quiet && <span className="h-0.5 rounded bg-rule" />}
                                        {day.stopped > 0 && (
                                            <span className="min-h-1 rounded-t bg-stop" style={height(day.stopped)} />
                                        )}
                                        {day.done > 0 && (
                                            <span
                                                className={`min-h-1 bg-sign ${day.stopped > 0 ? '' : 'rounded-t'}`}
                                                style={height(day.done)}
                                            />
                                        )}
                                    </span>
                                    <span
                                        className={`text-[0.6875rem] tabular-nums ${index === DAYS - 1 ? 'font-semibold text-ink' : 'text-muted'}`}
                                        aria-hidden="true"
                                    >
                                        {day.date.getDate()}
                                    </span>
                                </button>
                            </li>
                        );
                    })}
                </ul>
                <ul className="mt-3 flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted">
                    {(
                        [
                            ['Done', done, 'bg-sign', 'check'],
                            ['Stopped', stopped, 'bg-stop', 'stop'],
                        ] as const
                    ).map(([label, value, fill, icon]) => (
                        <li key={label} className="flex items-center gap-1.5">
                            <span className={`size-2.5 rounded-full ${fill}`} aria-hidden="true" />
                            <Icon name={icon} className="size-3" />
                            {label}
                            <span className="font-medium text-ink tabular-nums">{value}</span>
                        </li>
                    ))}
                </ul>
            </div>
        </Card>
    );
}

/** What became of a delivered change on its code host. */
const fates = {
    merged: { icon: 'merged', says: 'Merged', style: 'bg-sign text-white' },
    closed: { icon: 'stop', says: 'Closed without merging', style: 'bg-rule/60 text-muted' },
    updated: { icon: 'retry', says: 'Updated by a later attempt', style: 'bg-good/60 text-ink' },
    open: { icon: 'branch', says: 'Open for review', style: 'bg-good/60 text-ink' },
    local: { icon: 'check', says: 'Delivered', style: 'bg-sign text-white' },
} as const;

/** The changes that went out last. */
function Lately({ delivered }: { delivered: Delivered[] }) {
    return (
        <Card title="Delivered lately">
            {delivered.length === 0 ? (
                <Nothing icon="merged">Changes you approve show up here.</Nothing>
            ) : (
                <ul className="divide-y divide-rule border-t border-rule">
                    {delivered.map((run) => {
                        const fate = fates[run.outcome ?? (run.url ? 'open' : 'local')];
                        return (
                            <li key={run.id} className="flex items-center gap-3 px-5 py-3">
                                <span
                                    className={`flex size-8 shrink-0 items-center justify-center rounded-full ${fate.style}`}
                                    aria-hidden="true"
                                >
                                    <Icon name={fate.icon} className="size-4" />
                                </span>
                                <span className="min-w-0 flex-1">
                                    <Link
                                        href={`/runs/${run.id}`}
                                        className="block truncate text-sm font-medium hover:text-sign"
                                    >
                                        {run.title}
                                    </Link>
                                    <span className="block truncate text-xs text-muted">
                                        <ProjectName id={run.project_id} name={run.project} /> · {fate.says}
                                    </span>
                                </span>
                                {run.url && (
                                    <a
                                        href={run.url}
                                        target="_blank"
                                        rel="noreferrer"
                                        className="flex shrink-0 items-center gap-1.5 rounded-lg border border-rule px-2.5 py-1.5 text-xs font-medium hover:border-sign hover:text-sign"
                                    >
                                        {run.provider && (
                                            <Logo service={run.provider} name={run.provider} bare size="size-3.5" />
                                        )}
                                        {run.number === null ? 'Open' : `#${run.number}`}
                                    </a>
                                )}
                            </li>
                        );
                    })}
                </ul>
            )}
        </Card>
    );
}

const dollars = (cents: number) => `$${(cents / 100).toFixed(2)}`;

function Meter({
    name,
    logo,
    value,
    note,
    used,
    limit,
    href,
}: {
    name: string;
    logo?: string;
    value: string;
    note: string;
    used: number;
    limit: number | null;
    href: string;
}) {
    return (
        <li>
            <Link href={href} className="group block">
                <span className="mb-1.5 flex items-center gap-2 text-sm">
                    {logo ? <Logo service={logo} name={name} bare size="size-4" /> : <Icon name="cost" />}
                    <span className="min-w-0 flex-1 truncate group-hover:text-sign">{name}</span>
                    <span className="font-medium tabular-nums">{value}</span>
                </span>
                <UsageBar used={used} limit={limit} label={`${name}: ${value}, ${note}`} />
                <span className="mt-1 block text-xs text-muted">{note}</span>
            </Link>
        </li>
    );
}

/** How much of the person's plans is used, and of the budgets they manage this month. */
function Used({ usage }: { usage: Usage }) {
    const { claude, chatgpt, budgets } = usage;
    if (!claude && !chatgpt && budgets.length === 0) return null;
    const used = claude?.week_used_percent ?? null;
    const hours = claude?.five_hour_used_percent ?? null;
    const resets =
        claude?.five_hour_resets_at &&
        new Date(claude.five_hour_resets_at).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
    return (
        <Card title="Used so far">
            <ul className="grid gap-4 px-5 pb-5">
                {claude && hours !== null && (
                    <Meter
                        name="Claude plan, 5 hours"
                        logo="claude"
                        value={`${hours}%`}
                        note={[
                            resets && `Resets at ${resets}`,
                            claude.five_hour_limit_percent !== null &&
                                `runs stop at ${claude.five_hour_limit_percent}%`,
                        ]
                            .filter(Boolean)
                            .join(', ')}
                        used={hours}
                        limit={100}
                        href="/accounts"
                    />
                )}
                {claude && (
                    <Meter
                        name={hours === null ? 'Claude plan' : 'Claude plan, week'}
                        logo="claude"
                        value={used === null ? '–' : `${used}%`}
                        note={
                            used === null
                                ? 'Your Claude Code reports it after a run'
                                : claude.week_limit_percent === null
                                  ? 'Of this week'
                                  : `Of this week, runs stop at ${claude.week_limit_percent}%`
                        }
                        used={used ?? 0}
                        limit={100}
                        href="/accounts"
                    />
                )}
                {chatgpt && (
                    <Meter
                        name="ChatGPT plan"
                        logo="openai"
                        value={`${tokens(chatgpt.week_used)} tokens`}
                        note={
                            chatgpt.weekly_token_limit === null
                                ? 'This week, with no limit set'
                                : `This week, runs stop at ${tokens(chatgpt.weekly_token_limit)}`
                        }
                        used={chatgpt.week_used}
                        limit={chatgpt.weekly_token_limit}
                        href="/accounts"
                    />
                )}
                {budgets.map((budget) => (
                    <Meter
                        key={budget.organization}
                        name={budgets.length > 1 ? `API keys, ${budget.organization}` : 'API keys'}
                        value={dollars(budget.spent_cents)}
                        note={
                            budget.limit_cents === null
                                ? 'This month, with no limit set'
                                : `This month, of ${dollars(budget.limit_cents)}`
                        }
                        used={budget.spent_cents + budget.reserved_cents}
                        limit={budget.limit_cents}
                        href="/routes"
                    />
                ))}
            </ul>
        </Card>
    );
}
