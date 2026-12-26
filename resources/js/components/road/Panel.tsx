import { Link, usePage } from '@inertiajs/react';
import { type ReactNode, useEffect, useState } from 'react';

import type { RunStep, SharedProps } from '../../types';
import { asksAbout } from '../helper/asks';
import { askThis } from '../helper/store';
import { Icon, type IconName } from '../icons';
import { Logo, agentLogos } from '../logos';
import { hostNames } from '../map/LoopScene';
import { StepStrip, ago } from '../progress';
import { ProjectMark, ProjectName } from '../projects/Mark';
import { about, useChoice } from '../projects/choice';
import { agentLabels } from '../rules/summary';
import { type Waiting, WaitingList, kinds } from '../waiting';
import type { News } from './news';
import type { Layout, PlaceKey } from './places';
import { type RoadRun, ofRun, pace, tryAgain } from './runs';

/** What the panel can be about: a run, a place on the road, or one of the figures on the sign. */
export type Subject = { run: number } | { place: PlaceKey | 'road' | 'delivered' };

export interface PanelProps {
    subject: Subject;
    /** Whether the person picked it, so there is something to go back to. */
    picked: boolean;
    runs: RoadRun[];
    layout: Layout;
    waiting: { for_you: Waiting[]; for_others: number; more: number[] };
    /** How far the runs under way have got. */
    steps: Map<number, RunStep[]>;
    canStart: boolean;
    /** What the person's plan has left for agents, in a few words. */
    plan: string | null;
    onPick: (subject: Subject | null) => void;
    onPoint: (subject: Subject | null) => void;
}

const many = (count: number, one: string, more: string) => (count === 1 ? `1 ${one}` : `${count} ${more}`);

/** The time, a minute at a time, for how long things take. */
function useNow(): number {
    const [now, setNow] = useState(() => Date.now());
    useEffect(() => {
        const timer = setInterval(() => setNow(Date.now()), 20_000);
        return () => clearInterval(timer);
    }, []);
    return now;
}

/** What is picked on the road, and what the person can do about it. */
export function Panel(props: PanelProps) {
    const { subject, runs } = props;
    if ('run' in subject) {
        const run = runs.find((one) => one.id === subject.run);
        if (run) return <OneRun run={run} {...props} />;
        return (
            <Sheet title={`Run ${subject.run}`} {...props}>
                <Says>It has left the road since.</Says>
                <Actions>
                    <Go href={`/runs/${subject.run}`}>Open the run</Go>
                </Actions>
            </Sheet>
        );
    }
    return <Place place={subject.place} {...props} />;
}

function Sheet({
    title,
    mark,
    onPick,
    back = true,
    children,
}: {
    title: string;
    mark?: ReactNode;
    onPick: PanelProps['onPick'];
    /** Whether there is something behind it to go back to. */
    back?: boolean;
    children: ReactNode;
}) {
    return (
        <section aria-label={title} className="flex min-h-0 flex-1 flex-col">
            <header className="flex items-start gap-3 px-4 pt-4 pb-2">
                {mark}
                <h3 className="min-w-0 flex-1 font-semibold break-words">{title}</h3>
                {back && (
                    <button
                        type="button"
                        onClick={() => onPick(null)}
                        aria-label="Close"
                        className="-mt-1 -mr-1 rounded-lg p-1.5 text-muted hover:bg-paper hover:text-ink"
                    >
                        <Icon name="close" />
                    </button>
                )}
            </header>
            {children}
        </section>
    );
}

const Says = ({ children }: { children: ReactNode }) => <p className="px-4 pb-3 text-sm text-muted">{children}</p>;
const Actions = ({ children }: { children: ReactNode }) => (
    <div className="flex flex-wrap gap-2 px-4 pb-4">{children}</div>
);

function Go({
    href,
    icon,
    main = false,
    out = false,
    children,
}: {
    href: string;
    icon?: IconName;
    main?: boolean;
    /** Whether it leads out of Tollgate. */
    out?: boolean;
    children: ReactNode;
}) {
    const look = `inline-flex min-h-10 items-center justify-center gap-1.5 rounded-lg px-3.5 py-2 text-sm font-medium ${
        main ? 'bg-sign text-white hover:bg-sign-deep' : 'border border-rule bg-white hover:border-sign hover:text-sign'
    }`;
    const body = (
        <>
            {icon && <Icon name={icon} />}
            {children}
        </>
    );
    return out ? (
        <a href={href} target="_blank" rel="noreferrer" className={look}>
            {body}
        </a>
    ) : (
        <Link href={href} className={look}>
            {body}
        </Link>
    );
}

/** What each station means for the run that is there, in a person's words. */
const means: Record<RoadRun['station'], string> = {
    project: 'It gets a sealed copy of the project, so the agent never touches your real code.',
    sandbox: 'The agent works on its own copy. Nothing it does reaches your real code.',
    rules: 'Every file it touched is compared with your rules.',
    checks: 'Your checks run in a clean room the agent can’t reach.',
    gate: 'It passed your rules and checks. Only a person’s yes lets it out.',
    bridge: 'Someone approved it. Exactly that change is on its way out.',
    host: 'Exactly what was approved went out.',
    back: 'It was turned back, so nothing of it reached your code.',
};

function OneRun({ run, waiting, steps, canStart, onPick }: PanelProps & { run: RoadRun }) {
    const now = useNow();
    const { helper } = usePage<SharedProps>().props;
    const mine = waiting.for_you.find((item) => item.id === run.id && ofRun(item));
    const again = canStart ? tryAgain(run) : null;
    const known = steps.get(run.id);
    const { says, slow } = pace(run, now);
    const settled = run.station === 'back' || run.station === 'host';
    const to = `/runs/${run.id}`;
    const host = run.delivered?.provider ? hostNames[run.delivered.provider] : null;
    return (
        <Sheet
            title={run.title}
            onPick={onPick}
            mark={
                agentLogos[run.agent] ? (
                    <Logo service={agentLogos[run.agent]} name={agentLabels[run.agent] ?? run.agent} size="size-9" />
                ) : (
                    <span className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-paper text-muted">
                        <Icon name="terminal" className="size-4.5" />
                    </span>
                )
            }
        >
            <p className="flex flex-wrap items-center gap-x-2 gap-y-1 px-4 pb-3 text-xs text-muted">
                <ProjectName id={run.project} />
                <span>
                    Run {run.id}
                    {run.attempt > 1 && `, attempt ${run.attempt}`}
                </span>
            </p>
            <div className="px-4 pb-3">
                <p
                    className={`flex items-center gap-2 rounded-lg px-3 py-2 text-sm font-medium ${
                        run.yours ? 'bg-amber/25' : run.station === 'back' ? 'bg-stop/10 text-stop' : 'bg-tint'
                    }`}
                >
                    <Icon
                        name={run.yours ? 'waiting' : run.station === 'back' ? 'stop' : settled ? 'check' : 'progress'}
                        className="size-4 shrink-0"
                    />
                    {run.says}
                </p>
                <p className="mt-2 text-sm">
                    {run.stopped?.why ? <span className="break-words">{run.stopped.why}</span> : means[run.station]}
                </p>
                <dl className="mt-3 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-sm">
                    <dt className="text-muted">Agent</dt>
                    <dd>{agentLabels[run.agent] ?? run.agent}</dd>
                    <dt className="text-muted">{settled ? 'When' : 'Here for'}</dt>
                    <dd>{settled ? ago(run.since) : says}</dd>
                    {run.files !== null && (
                        <>
                            <dt className="text-muted">Changes</dt>
                            <dd>{many(run.files, 'file', 'files')}</dd>
                        </>
                    )}
                </dl>
                {slow && !run.yours && (
                    <p className="mt-3 flex gap-2 rounded-lg border border-amber bg-amber/10 px-3 py-2 text-sm">
                        <Icon name="clock" className="mt-0.5 size-4 shrink-0" />
                        This takes much longer than it usually does. Have a look at what it is doing.
                    </p>
                )}
                {known && (
                    <div className="mt-3">
                        <StepStrip steps={known} />
                    </div>
                )}
            </div>
            <Actions>
                {mine ? (
                    <Go href={kinds[mine.kind].href(mine.id)} main icon={kinds[mine.kind].icon}>
                        {mine.kind === 'change'
                            ? 'Review the change'
                            : mine.kind === 'plan'
                              ? 'Read the plan'
                              : 'Open it in Claude Code'}
                    </Go>
                ) : again ? (
                    <>
                        <Go href={again} main icon="retry">
                            Try again
                        </Go>
                        <Go href={to}>Open the run</Go>
                    </>
                ) : run.delivered?.url ? (
                    <>
                        <Go href={run.delivered.url} main out icon="branch">
                            Open {run.delivered.number === null ? 'it' : `#${run.delivered.number}`}
                            {host && ` on ${host}`}
                        </Go>
                        <Go href={to}>What changed</Go>
                    </>
                ) : (
                    <Go href={to} main={slow}>
                        {settled ? 'Open the run' : 'Watch it work'}
                    </Go>
                )}
            </Actions>
            {helper && <Questions run={run} claude={helper.claude} />}
        </Sheet>
    );
}

/** What an AI can say about the run, one press away. */
function Questions({ run, claude }: { run: RoadRun; claude: boolean }) {
    const page = usePage<SharedProps & { errors?: Record<string, string> }>();
    const asks = asksAbout(run, claude).slice(0, 2);
    if (asks.length === 0) return null;
    return (
        <div className="flex flex-wrap items-center gap-2 border-t border-rule px-4 py-3">
            <Icon name="helper" className="size-4 shrink-0 text-sign" />
            <span className="sr-only">Ask AI</span>
            {asks.map((ask) => (
                <button
                    key={ask.says}
                    type="button"
                    onClick={() => void askThis(ask, page.url, page.props.errors ?? {})}
                    className="rounded-full border border-rule bg-white px-3 py-1.5 text-left text-xs hover:border-sign hover:text-sign"
                >
                    {ask.says}
                </button>
            ))}
        </div>
    );
}

/** Runs in a list. Pressing one goes to its truck. */
function Runs({
    runs,
    empty,
    act,
    onPick,
    onPoint,
}: {
    runs: RoadRun[];
    empty: ReactNode;
    /** What can be done about one without opening it first. */
    act?: (run: RoadRun) => ReactNode;
} & Pick<PanelProps, 'onPick' | 'onPoint'>) {
    const now = useNow();
    if (runs.length === 0) return <Says>{empty}</Says>;
    return (
        <ul className="divide-y divide-rule border-t border-rule">
            {runs.map((run) => {
                const { says, slow } = pace(run, now);
                const settled = run.station === 'back' || run.station === 'host';
                return (
                    <li
                        key={run.id}
                        onMouseEnter={() => onPoint({ run: run.id })}
                        onMouseLeave={() => onPoint(null)}
                        className="flex items-center gap-2 pr-3 hover:bg-paper/60"
                    >
                        <button
                            type="button"
                            onClick={() => onPick({ run: run.id })}
                            className="flex min-w-0 flex-1 items-start gap-2.5 py-2.5 pl-4 text-left"
                        >
                            <span className="mt-0.5">
                                <ProjectMark id={run.project} />
                            </span>
                            <span className="min-w-0 flex-1">
                                <span className="line-clamp-2 text-sm font-medium break-words">{run.title}</span>
                                {run.stopped?.why && (
                                    <span className="line-clamp-2 text-xs break-words">{run.stopped.why}</span>
                                )}
                                <span className="block text-xs text-muted">
                                    {run.says}, {settled ? ago(run.since) : says}
                                </span>
                                {slow && !run.yours && (
                                    <span className="mt-1 inline-flex items-center gap-1 rounded bg-amber/20 px-1.5 py-0.5 text-xs font-medium">
                                        <Icon name="clock" className="size-3" />
                                        Slower than usual
                                    </span>
                                )}
                            </span>
                        </button>
                        {act?.(run)}
                    </li>
                );
            })}
        </ul>
    );
}

const small =
    'flex shrink-0 items-center gap-1 rounded-lg border border-rule bg-white px-2.5 py-1.5 text-xs font-medium hover:border-sign hover:text-sign';

function Place(props: PanelProps & { place: PlaceKey | 'road' | 'delivered' }) {
    const { place, picked, runs, layout, waiting, canStart, plan, onPick, onPoint } = props;
    const { find, id: chosen, projects, to } = useChoice();
    const at = (...stations: RoadRun['station'][]) => runs.filter((run) => stations.includes(run.station));
    const list = { onPick, onPoint };
    const start = (project?: number) =>
        canStart && (
            <Go href={project ? `/runs/create?project_id=${project}` : '/runs/create'} main icon="plus">
                {project ? 'Start a run here' : 'Start a run'}
            </Go>
        );
    const retry = (run: RoadRun) => {
        const again = canStart ? tryAgain(run) : null;
        return (
            again && (
                <Link href={again} className={small}>
                    <Icon name="retry" className="size-3.5" />
                    Try again
                </Link>
            )
        );
    };
    const open = (run: RoadRun) =>
        run.delivered?.url && (
            <a href={run.delivered.url} target="_blank" rel="noreferrer" className={small}>
                {run.delivered.provider && (
                    <Logo service={run.delivered.provider} name={run.delivered.provider} bare size="size-3.5" />
                )}
                {run.delivered.number === null ? 'Open' : `#${run.delivered.number}`}
            </a>
        );

    if (place.startsWith('project:')) {
        const id = Number(place.slice(8));
        const project = find(id);
        return (
            <Sheet title={project?.name ?? 'Project'} mark={<ProjectMark id={id} size="medium" />} onPick={onPick}>
                {project && project.waiting > 0 && (
                    <Says>
                        {many(project.waiting, 'thing waits', 'things wait')}
                        {project.more && ' or more'} for you here.
                    </Says>
                )}
                <Actions>
                    {start(id)}
                    <Go
                        href={about('/dashboard', chosen === id ? 'all' : id)}
                        icon={chosen === id ? 'layers' : 'folder'}
                    >
                        {chosen === id ? 'Show every project' : 'Only this project'}
                    </Go>
                </Actions>
                <Runs runs={runs.filter((run) => run.project === id)} empty="Nothing of it is on the road." {...list} />
            </Sheet>
        );
    }
    if (place.startsWith('host:')) {
        const index = Number(place.slice(5));
        const host = layout.hosts[index];
        const name = hostNames[host] ?? host;
        const here = at('bridge', 'host').filter((run) => {
            const its = layout.hosts.indexOf(run.delivered?.provider ?? 'local');
            return (its === -1 ? layout.hosts.length - 1 : its) === index;
        });
        return (
            <Sheet
                title={name}
                onPick={onPick}
                mark={host === 'local' ? undefined : <Logo service={host} name={name} />}
            >
                <Says>
                    {host === 'local'
                        ? 'What you approve becomes a branch in the project’s own folder.'
                        : `What you approve becomes a pull request on ${name}.`}
                </Says>
                <Runs runs={here} empty="Changes you approve arrive here." act={open} {...list} />
            </Sheet>
        );
    }
    switch (place) {
        case 'gate': {
            const count = waiting.for_you.length;
            const others = waiting.for_others > 0 && (
                <Link
                    href={to('/runs?show=awaiting_approval')}
                    className="text-sign underline-offset-2 hover:underline"
                >
                    {many(waiting.for_others, 'change waits', 'changes wait')} for someone else
                </Link>
            );
            return (
                <Sheet
                    title={count === 0 ? 'Nothing waits for you' : 'Waiting for you'}
                    back={picked}
                    onPick={onPick}
                    mark={
                        <span className="flex size-7 shrink-0 items-center justify-center rounded-full bg-amber text-sm font-semibold tabular-nums">
                            {count}
                            {waiting.more.length > 0 && '+'}
                        </span>
                    }
                >
                    {count === 0 ? (
                        <Says>
                            You’re all caught up. {others}
                            {others && '.'}
                        </Says>
                    ) : (
                        <div className="border-t border-rule">
                            <WaitingList
                                waiting={waiting.for_you}
                                onPoint={(item) => onPoint(item && ofRun(item) ? { run: item.id } : null)}
                            />
                            {others && <p className="border-t border-rule px-4 py-3 text-sm">{others}</p>}
                        </div>
                    )}
                </Sheet>
            );
        }
        case 'sandboxes': {
            const here = at('sandbox');
            return (
                <Sheet title="Sandboxes" onPick={onPick}>
                    <Says>
                        Each agent works on its own copy here, away from your real code.
                        {plan && ` ${plan}`}
                    </Says>
                    <Actions>{start()}</Actions>
                    <Runs runs={here} empty="No agent is at work." {...list} />
                </Sheet>
            );
        }
        case 'rules':
            return (
                <Sheet title="Your rules" onPick={onPick}>
                    <Says>Every file a change touches is compared with them. What breaks one is turned back.</Says>
                    <Actions>
                        <Go href={to('/rule-sets')} main icon="rules">
                            See your rules
                        </Go>
                        <Go href={to('/security')} icon="guard">
                            Security lists
                        </Go>
                    </Actions>
                    <Runs
                        runs={runs.filter((run) => run.station === 'rules' || run.status === 'rejected')}
                        empty="No change broke a rule this week."
                        act={retry}
                        {...list}
                    />
                </Sheet>
            );
        case 'checks':
            return (
                <Sheet title="Checks" onPick={onPick}>
                    <Says>{means.checks} AI reviewers read the change here too, if your rules ask for them.</Says>
                    <Runs runs={at('checks')} empty="No checks are running." {...list} />
                </Sheet>
            );
        case 'back':
            return (
                <Sheet title="Turned back" onPick={onPick}>
                    <Says>What a rule, a check or a person stopped this week. None of it reached your code.</Says>
                    <Runs runs={at('back')} empty="Nothing was turned back." act={retry} {...list} />
                    <Actions>
                        <Go href={to('/runs?show=stopped')}>All that stopped</Go>
                    </Actions>
                </Sheet>
            );
        case 'delivered':
            return (
                <Sheet title="Delivered" onPick={onPick}>
                    <Says>Exactly what was approved, and what became of it.</Says>
                    <Runs runs={at('bridge', 'host')} empty="Changes you approve arrive here." act={open} {...list} />
                    <Actions>
                        <Go href={to('/runs?show=done')}>All that is done</Go>
                    </Actions>
                </Sheet>
            );
        case 'projects':
            return (
                <Sheet title="More projects" onPick={onPick}>
                    <Says>The busiest ones have a garage on the road.</Says>
                    <ul className="divide-y divide-rule border-t border-rule">
                        {projects
                            .filter(({ id }) => !layout.garages.includes(id))
                            .map(({ id, name }) => (
                                <li key={id}>
                                    <button
                                        type="button"
                                        onClick={() => onPick({ place: `project:${id}` })}
                                        className="flex w-full items-center gap-2.5 px-4 py-2.5 text-left text-sm hover:bg-paper/60"
                                    >
                                        <ProjectMark id={id} />
                                        <span className="min-w-0 truncate">{name}</span>
                                    </button>
                                </li>
                            ))}
                    </ul>
                </Sheet>
            );
        default: {
            const here = at('project', 'sandbox', 'rules', 'checks', 'gate', 'bridge');
            return (
                <Sheet title={here.length === 0 ? 'The road is free' : 'On the road'} back={picked} onPick={onPick}>
                    {here.length === 0 && <Says>No agent is at work. Give one a task, and follow it here.</Says>}
                    <Actions>{start()}</Actions>
                    {here.length > 0 && <Runs runs={here} empty="" {...list} />}
                </Sheet>
            );
        }
    }
}

/** What happened while the person was away. */
export function Since({
    news,
    at,
    onPick,
    onSeen,
}: {
    news: News[];
    /** When they last looked. */
    at: number;
    onPick: PanelProps['onPick'];
    onSeen: () => void;
}) {
    if (news.length === 0) return null;
    const shown = news.slice(0, 4);
    return (
        <section aria-label="Since you last looked" className="border-b border-rule bg-tint px-4 py-3">
            <div className="flex items-baseline justify-between gap-3">
                <h3 className="text-sm font-semibold">Since you looked {ago(new Date(at).toISOString())}</h3>
                <button
                    type="button"
                    onClick={onSeen}
                    className="shrink-0 text-xs font-medium text-sign underline-offset-2 hover:underline"
                >
                    Got it
                </button>
            </div>
            <ul className="mt-1.5 grid grid-cols-1 gap-1">
                {shown.map(({ run, says }) => (
                    <li key={run.id}>
                        <button
                            type="button"
                            onClick={() => onPick({ run: run.id })}
                            className="flex w-full items-center gap-2 text-left text-sm hover:text-sign"
                        >
                            <ProjectMark id={run.project} />
                            <span className="min-w-0 flex-1 truncate">{run.title}</span>
                            <span className="shrink-0 text-xs text-muted">{says}</span>
                        </button>
                    </li>
                ))}
            </ul>
            {news.length > shown.length && (
                <p className="mt-1.5 text-xs text-muted">And {news.length - shown.length} more</p>
            )}
        </section>
    );
}
