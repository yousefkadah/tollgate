import { Link, usePage, usePoll } from '@inertiajs/react';
import { type ReactNode, useEffect, useState } from 'react';

import Layout from '../components/Layout';
import GuideCard from '../components/guide';
import { PutBack, type PutBackState } from '../components/exports/PutBack';
import { Icon } from '../components/icons';
import { Logo } from '../components/logos';
import type { SystemMapData } from '../components/map/system';
import { Dot } from '../components/overview';
import { type HomeData, Overview, type OverviewCard, ProjectHeading, ProjectHome } from '../components/projects/Home';
import { Elsewhere } from '../components/projects/Switcher';
import type { Subject } from '../components/road/Panel';
import { RoadCard } from '../components/road/RoadCard';
import type { DeliveredRun } from '../components/road/runs';
import { UsageBar, tokens } from '../components/tokens';
import type { Waiting } from '../components/waiting';
import type { RunStep, SharedProps } from '../types';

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
    running: { id: number; steps: RunStep[] }[];
    delivered: DeliveredRun[];
    history: Quarter[];
    usage: Usage;
    /** The organization this person may add a project to here, if there is one. */
    addProject: number | null;
    canStart: boolean;
}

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

    const [picked, setPicked] = useState<Subject | null>(null);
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
                                        <a
                                            href="#road"
                                            onClick={() => setPicked({ place: 'gate' })}
                                            className="text-sign underline-offset-2 hover:underline"
                                        >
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
                        <RoadCard
                            map={map}
                            waiting={waiting}
                            counts={counts}
                            running={running}
                            delivered={delivered}
                            plan={planLeft(usage)}
                            canStart={canStart}
                            picked={picked}
                            onPick={setPicked}
                        />
                        {home && <ProjectHome home={home} />}
                        <Overview cards={overview} />
                        <div className="grid items-start gap-6 @3xl:grid-cols-2">
                            <TwoWeeks history={history} />
                            <Used usage={usage} />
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

/** What a Claude plan has left for agents, for whoever thinks of starting one. */
function planLeft({ claude }: Usage): string | null {
    const used = claude?.five_hour_used_percent ?? null;
    return used === null ? null : `Your Claude plan is ${used}% used for these 5 hours.`;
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
