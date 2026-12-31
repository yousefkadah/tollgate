import { Form, Link, router } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import Layout, { Section } from '../../components/Layout';
import DraftNote from '../../components/helper/DraftNote';
import { useDraft } from '../../components/helper/store';
import { Icon, type IconName } from '../../components/icons';
import { ToldList, lessonsOf } from '../../components/lessons/OnRun';
import type { ToldLesson } from '../../components/lessons/types';
import { Logo } from '../../components/logos';
import { OWN_COMPUTER } from '../../components/rules/summary';
import { forget, none, useMarks } from '../../components/report/marks';
import { taskOf } from '../../components/report/task';
import type { Picked } from '../../components/report/types';
import { SecurityPicker } from '../../components/security/Picker';
import type { Topic } from '../../components/security/types';
import TaskPicker from '../../components/task/TaskPicker';
import type { System } from '../../components/task/tasks';
import { Pair } from '../../components/teams/Pair';
import { useChoice } from '../../components/projects/choice';
import type { Project, Provider, RunMode, TicketSource } from '../../types';

interface Props {
    projects: Project[];
    /** The system its organization built itself, for each project that can get a task from one. */
    systems: Record<number, System>;
    preview: {
        project_id: number | null;
        provider: Provider | null;
        reference: string | null;
        after: number | null;
        suggestion: number | null;
        again: number | null;
        report: number | null;
        points: string | null;
    };
    ticket: TicketSource | null;
    agentText: string | null;
    /** The task that follows from a change to a project this one uses. */
    followOn: string | null;
    /** The task that carries out a suggestion from the Structure page or the Security page. */
    suggested: string | null;
    /** The run that was turned back and whose task is tried again. */
    again: { run: number; task: string; why: string | null; mode: RunMode } | null;
    /** What was picked from the report of a run that only analyzed. */
    report: Picked | null;
    /** The security lists that suggestion is about, by key. */
    suggestedLists: string[];
    /** Every security list there is. */
    securityLists: Topic[];
    previewError: string | null;
    /** The projects whose rules let people run Claude Code on their own computer. */
    ownComputer: number[];
    /** Why Tollgate can't start it for this person, who then opens it in a terminal. */
    claudeWaits: string | null;
    /** How many agents the rules let share a task in each project. */
    teamSizes: Record<number, number>;
    /** What the rules say about a test writer in each project. */
    testWriters: Record<number, TestWriter>;
    /** What an agent on each project is told by earlier runs, where the rules pass that on. */
    lessons: Record<number, ToldLesson[]>;
    /** The organization this person may add a project to here, if there is one. */
    addProject: number | null;
}

interface TestWriter {
    /** Where it may write. */
    places: string[];
    /** Whether every run gets one. */
    always: boolean;
    /** Why there can't be one, if there can't. */
    refusal: string | null;
    /** The protected paths that keep it from the tests, and the rules that say so, if they are this person's to change. */
    closed: string[];
    closed_by: { id: number; name: string }[];
}

const providers: { value: Provider; label: string; name: string; example: string }[] = [
    { value: 'github', label: 'GitHub issue', name: 'GitHub', example: 'owner/repo#12' },
    { value: 'gitlab', label: 'GitLab issue', name: 'GitLab', example: 'group/project#12' },
    { value: 'jira', label: 'Jira issue', name: 'Jira', example: 'ABC-12' },
    { value: 'linear', label: 'Linear issue', name: 'Linear', example: 'ENG-12' },
];

const modes: { value: string; label: string; note: string; icon: IconName }[] = [
    { value: 'analyze', label: 'Analyze', note: 'Report findings, change nothing', icon: 'analyze' },
    { value: 'assist', label: 'Assist', note: 'Change and verify, deliver nothing', icon: 'assist' },
    { value: 'build', label: 'Build', note: 'Change, verify, and deliver after approval', icon: 'build' },
];

/** Why the task that is tried again didn't work before, so the person can write it better. */
function Again({ run, why }: { run: number; why: string | null }) {
    return (
        <div className="mb-4 flex items-start gap-3 rounded-lg border border-stop/40 bg-white px-4 py-3 text-sm">
            <Icon name="retry" className="mt-0.5 size-4 shrink-0 text-stop" />
            <div className="min-w-0">
                <p className="font-medium">
                    This is the task of{' '}
                    <Link href={`/runs/${run}`} className="text-sign underline-offset-2 hover:underline">
                        run {run}
                    </Link>
                    , which was turned back
                </p>
                {why && <p className="mt-0.5 break-words">{why}</p>}
                <p className="mt-1 text-muted">Change what the agent should do differently, then start.</p>
            </div>
        </div>
    );
}

/** Where the task came from when a person picked points in a report, and that their notes are in it. */
function FromPoints({ picked, noted }: { picked: Picked; noted: boolean }) {
    const count = picked.points.length;
    return (
        <div className="mb-4 flex items-start gap-3 rounded-lg border border-sign/30 bg-tint px-4 py-3 text-sm">
            <Icon name="analyze" className="mt-0.5 size-4 shrink-0 text-sign" />
            <div className="min-w-0">
                <p className="font-medium">
                    Tollgate wrote this task from{' '}
                    {count === 0 ? 'the report' : count === 1 ? 'one point' : `${count} points`} of{' '}
                    <Link href={`/runs/${picked.run}#report`} className="text-sign underline-offset-2 hover:underline">
                        run {picked.run}
                    </Link>
                    {noted && ', with your notes'}
                </p>
                <p className="mt-0.5 text-muted">
                    Read it, and write into it whatever else the agent should know. Then press Start run.
                </p>
            </div>
        </div>
    );
}

/** The agents a run can use, each with the logo of whoever makes it or an icon for the project's own. */
const agents: { value: string; label: string; note: string; logo?: string; icon?: IconName }[] = [
    { value: 'command', label: "The project's own command", note: 'Whatever the project runs', icon: 'terminal' },
    { value: 'claude-code', label: 'Claude Code', note: 'Anthropic route', logo: 'claude' },
    { value: 'codex', label: 'Codex CLI', note: 'OpenAI route', logo: 'openai' },
    { value: 'gemini', label: 'Gemini CLI', note: 'Google route', logo: 'google' },
    {
        value: OWN_COMPUTER,
        label: 'Claude Code on your computer',
        note: 'Your own Claude plan, on the computer Tollgate runs on',
        logo: 'claude',
    },
    {
        value: 'acp',
        label: 'ACP agent',
        note: "The project's command, over the Agent Client Protocol",
        icon: 'protocol',
    },
];

/** A choice drawn as a card: a radio button that keeps its name and value for the form. */
function Choice({
    name,
    value,
    defaultChecked,
    mark,
    label,
    note,
    onPick,
}: {
    name: string;
    value: string;
    defaultChecked: boolean;
    mark: ReactNode;
    label: string;
    note: string;
    onPick?: () => void;
}) {
    return (
        <label className="block cursor-pointer">
            <input
                type="radio"
                name={name}
                value={value}
                defaultChecked={defaultChecked}
                onChange={onPick}
                className="peer sr-only"
            />
            <span className="flex h-full items-start gap-3 rounded-xl border border-rule bg-white p-3 transition peer-checked:border-sign peer-checked:ring-2 peer-checked:ring-sign/20 peer-focus-visible:outline-3 peer-focus-visible:outline-amber hover:border-sign/50">
                {mark}
                <span className="min-w-0">
                    <span className="block text-sm font-medium">{label}</span>
                    <span className="block text-xs text-muted">{note}</span>
                </span>
            </span>
        </label>
    );
}

/** The agents that need the project's own command, which one added from the console has none of. */
const commanded = ['command', 'acp'];

/**
 * The agents as cards for a form's `agent` field: only `allowed` in that order, or else all of them,
 * with the person's own computer only if the rules let them use it, and the project's command only if
 * it has one. The first is chosen to start with: their own Claude Code where there is no command.
 * `children` are there while their own Claude Code is chosen.
 */
export function AgentPicker({
    allowed,
    ownComputer = false,
    command = true,
    children,
}: {
    allowed?: string[];
    ownComputer?: boolean;
    command?: boolean;
    children?: ReactNode;
}) {
    const shown = allowed
        ? allowed.map(
              (value) =>
                  agents.find((agent) => agent.value === value) ?? {
                      value,
                      label: value,
                      note: '',
                      icon: 'terminal' as IconName,
                  },
          )
        : agents
              .filter((agent) => agent.value !== OWN_COMPUTER || ownComputer)
              .filter((agent) => command || !commanded.includes(agent.value))
              .sort((a, b) => (command ? 0 : Number(b.value === OWN_COMPUTER) - Number(a.value === OWN_COMPUTER)));
    const [picked, setPicked] = useState(shown[0]?.value);
    const cards = (
        <div className="grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
            {shown.map((agent, index) => (
                <Choice
                    key={agent.value}
                    name="agent"
                    value={agent.value}
                    defaultChecked={index === 0}
                    mark={
                        agent.logo ? (
                            <Logo service={agent.logo} name={agent.label} />
                        ) : (
                            <IconTile name={agent.icon ?? 'terminal'} />
                        )
                    }
                    label={agent.label}
                    note={agent.note}
                    onPick={() => setPicked(agent.value)}
                />
            ))}
        </div>
    );
    return (
        <>
            {cards}
            {picked === OWN_COMPUTER && children}
        </>
    );
}

/** Whether their own Claude Code starts with the run, or waits for them to open it in a terminal. */
function HowItRuns({ waits, reports }: { waits: string | null; reports: boolean }) {
    const [alone, setAlone] = useState(true);
    // There is no change to work on together.
    if (waits === null && reports) {
        return (
            <p className="mt-2 flex items-start gap-2 rounded-xl bg-paper p-3 text-sm">
                <input type="hidden" name="alone" value="1" />
                <Icon name="analyze" className="mt-0.5 size-4 shrink-0 text-sign" />
                <span className="min-w-0">
                    Claude Code starts with the run and reads the code by itself. It changes nothing, and its report
                    comes to the run’s page.
                </span>
            </p>
        );
    }
    if (waits !== null) {
        return (
            <p className="mt-2 flex items-start gap-2 rounded-xl bg-paper p-3 text-sm">
                <Icon name="terminal" className="mt-0.5 size-4 shrink-0 text-muted" />
                <span className="min-w-0 break-words">
                    You open it with one command in a terminal, once the run is ready. {waits}
                </span>
            </p>
        );
    }
    const ways: { by: boolean; icon: IconName; label: string; note: string }[] = [
        {
            by: true,
            icon: 'runs',
            label: 'It works by itself',
            note: 'It starts with the run. You can watch it, stop it, or close the page.',
        },
        {
            by: false,
            icon: 'terminal',
            label: 'You work with it',
            note: 'You open it in a terminal and talk with it while it works.',
        },
    ];
    return (
        <div className="mt-2 grid gap-2 rounded-xl bg-paper p-3 sm:grid-cols-2">
            {alone && <input type="hidden" name="alone" value="1" />}
            <p className="flex items-center gap-2 text-sm font-medium sm:col-span-2">
                <Logo service="claude" name="Claude Code" bare size="size-4" />
                Claude Code on your computer
            </p>
            {ways.map(({ by, icon, label, note }) => (
                <button
                    key={label}
                    type="button"
                    aria-pressed={alone === by}
                    onClick={() => setAlone(by)}
                    className={`flex items-start gap-3 rounded-lg border bg-white px-3 py-2 text-left text-sm hover:border-sign/50 ${
                        alone === by ? 'border-sign ring-2 ring-sign/20' : 'border-rule'
                    }`}
                >
                    <Icon
                        name={icon}
                        className={`mt-0.5 size-4 shrink-0 ${alone === by ? 'text-sign' : 'text-muted'}`}
                    />
                    <span className="min-w-0">
                        <span className="block font-medium">{label}</span>
                        <span className="block text-xs text-muted">{note}</span>
                    </span>
                </button>
            ))}
        </div>
    );
}

/** One agent for the whole task, or several that share it, as many as the rules let. */
function Workers({ most, asked = false }: { most: number; asked?: boolean }) {
    const [team, setTeam] = useState(asked);
    const [atOnce, setAtOnce] = useState(false);
    if (most < 2) return null;
    const card = (chosen: boolean) =>
        `flex w-full items-center gap-4 rounded-xl border bg-white p-3 text-left transition hover:border-sign/50 ${
            chosen ? 'border-sign ring-2 ring-sign/20' : 'border-rule'
        }`;
    return (
        <fieldset className="mt-5">
            <legend className="mb-2 text-sm font-medium">Who works on it</legend>
            <div className="grid gap-2 sm:grid-cols-2">
                <button type="button" aria-pressed={!team} onClick={() => setTeam(false)} className={card(!team)}>
                    <Shape agents={1} on={!team} />
                    <span className="min-w-0">
                        <span className="block text-sm font-medium">One agent</span>
                        <span className="block text-xs text-muted">Best for a small or narrow task</span>
                    </span>
                </button>
                <button type="button" aria-pressed={team} onClick={() => setTeam(true)} className={card(team)}>
                    <Shape agents={Math.min(most, 4)} on={team} />
                    <span className="min-w-0">
                        <span className="block text-sm font-medium">A team of up to {most}</span>
                        <span className="block text-xs text-muted">
                            Split a big task, work at the same time, approve one change
                        </span>
                    </span>
                </button>
            </div>
            {team && (
                <div className="mt-2 rounded-xl bg-paper p-3 text-sm">
                    <input type="hidden" name="team" value="1" />
                    {atOnce && <input type="hidden" name="start_at_once" value="1" />}
                    <p className="text-muted">
                        One agent, the lead, reads the code and plans who does what. It uses more of your plan or budget
                        than one agent would.
                    </p>
                    <div className="mt-3 grid gap-2 sm:grid-cols-2">
                        {[
                            {
                                at: false,
                                label: 'Show me the plan first',
                                note: 'Change what you like, then start them',
                            },
                            { at: true, label: 'Start at once', note: 'As soon as there is a plan' },
                        ].map((choice) => (
                            <button
                                key={choice.label}
                                type="button"
                                aria-pressed={atOnce === choice.at}
                                onClick={() => setAtOnce(choice.at)}
                                className={`rounded-lg border bg-white px-3 py-2 text-left ${
                                    atOnce === choice.at ? 'border-sign ring-2 ring-sign/20' : 'border-rule'
                                }`}
                            >
                                <span className="block font-medium">{choice.label}</span>
                                <span className="block text-xs text-muted">{choice.note}</span>
                            </button>
                        ))}
                    </div>
                </div>
            )}
        </fieldset>
    );
}

/** Whether another agent writes the tests before anyone writes the code. */
function TestsFirst({ writer, asked = false }: { writer: TestWriter; asked?: boolean }) {
    const { places, always, refusal, closed, closed_by } = writer;
    const [chosen, setChosen] = useState(asked);
    const on = refusal === null && (always || chosen);
    if (refusal !== null) {
        return (
            <fieldset className="mt-5">
                <legend className="mb-2 text-sm font-medium">Who writes the tests</legend>
                <div
                    className={`flex flex-wrap items-center gap-x-4 gap-y-3 rounded-xl border border-dashed bg-paper/60 p-3 text-sm ${always || asked ? 'border-amber' : 'border-rule'}`}
                >
                    <Pair on={false} />
                    <div className="min-w-0 flex-1 basis-60">
                        <p className="font-medium">Another agent could write the tests first</p>
                        <p className="text-xs break-words text-muted">
                            {closed.length > 0 ? (
                                <>
                                    Your rules keep every agent from{' '}
                                    <code className="font-mono">{closed.join(', ')}</code>, a test writer too.{' '}
                                    {closed_by.length > 0
                                        ? 'You can let only a test writer in. Whoever writes the code still can’t touch them.'
                                        : 'A chief engineer can let only a test writer in.'}
                                </>
                            ) : (
                                refusal
                            )}
                        </p>
                        {always && (
                            <p className="mt-1 text-xs font-medium">
                                They also ask for a test writer in every run, so none can start here until that is
                                changed.
                            </p>
                        )}
                    </div>
                    {closed_by.map((rules) => (
                        <Link
                            key={rules.id}
                            href={`/rule-sets/${rules.id}/versions/create?turn_on=test_writer`}
                            className="flex min-h-10 items-center gap-1.5 rounded-lg border border-rule bg-white px-3 py-2 font-medium text-sign hover:border-sign"
                        >
                            <Icon name="lock" className="size-4" />
                            {closed_by.length > 1 ? `Let it in: ${rules.name}` : 'Let a test writer in'}
                        </Link>
                    ))}
                </div>
            </fieldset>
        );
    }
    return (
        <fieldset className="mt-5">
            <legend className="mb-2 text-sm font-medium">Who writes the tests</legend>
            {on && <input type="hidden" name="tests_first" value="1" />}
            <button
                type="button"
                role="switch"
                aria-checked={on}
                disabled={always}
                onClick={() => setChosen(!chosen)}
                className={`flex w-full flex-wrap items-center gap-x-4 gap-y-2 rounded-xl border bg-white p-3 text-left transition ${
                    on ? 'border-sign ring-2 ring-sign/20' : 'border-rule hover:border-sign/50'
                }`}
            >
                <Pair on={on} />
                <span className="min-w-0 flex-1 basis-52">
                    <span className="block text-sm font-medium">Another agent writes the tests first</span>
                    <span className="block text-xs text-muted">
                        {always
                            ? 'Your rules ask for it in every run. Whoever writes the code can’t change the tests.'
                            : 'Whoever writes the code can’t change them, so no agent grades its own work. It uses a second agent.'}
                    </span>
                    {on && (
                        <span className="mt-1 block truncate font-mono text-xs text-muted" title={places.join('\n')}>
                            {places.slice(0, 3).join(', ')}
                            {places.length > 3 && ` +${places.length - 3}`}
                        </span>
                    )}
                </span>
                {always ? (
                    <span className="flex items-center gap-1 rounded-full bg-tint px-2.5 py-1 text-xs font-medium text-sign">
                        <Icon name="lock" className="size-3" />
                        By your rules
                    </span>
                ) : (
                    <span
                        aria-hidden="true"
                        className={`flex h-6 w-11 shrink-0 items-center rounded-full p-0.5 transition-colors ${on ? 'bg-sign' : 'bg-rule'}`}
                    >
                        <span
                            className={`size-5 rounded-full bg-white shadow-sm transition-transform ${on ? 'translate-x-5' : ''}`}
                        />
                    </span>
                )}
            </button>
        </fieldset>
    );
}

/** How a task goes through one agent, or is split and comes together again. */
function Shape({ agents, on }: { agents: number; on: boolean }) {
    const rows = Array.from({ length: agents }, (_, index) => 24 + (index - (agents - 1) / 2) * 11);
    return (
        <svg viewBox="0 0 84 48" className="h-12 w-21 shrink-0" aria-hidden="true">
            {rows.map((y) => (
                <path
                    key={y}
                    d={`M8 24 C24 24 22 ${y} 36 ${y} H48 C62 ${y} 60 24 76 24`}
                    fill="none"
                    strokeWidth="2"
                    strokeDasharray={on ? '6 5' : undefined}
                    className={on ? 'map-flow stroke-live' : 'stroke-rule'}
                />
            ))}
            <circle cx="8" cy="24" r="4" className={on ? 'fill-sign' : 'fill-muted/50'} />
            {rows.map((y) => (
                <rect
                    key={y}
                    x="36"
                    y={y - 4}
                    width="12"
                    height="8"
                    rx="2.5"
                    className={on ? 'fill-sign' : 'fill-muted/50'}
                />
            ))}
            <circle cx="76" cy="24" r="4" className={on ? 'fill-amber' : 'fill-muted/50'} />
        </svg>
    );
}

/** An icon in the same tile a logo sits in. */
function IconTile({ name }: { name: IconName }) {
    return (
        <span className="flex size-9 shrink-0 items-center justify-center rounded-lg border border-rule bg-white text-sign">
            <Icon name={name} className="size-5" />
        </span>
    );
}

export default function Create({
    projects,
    systems,
    preview,
    ticket,
    agentText,
    followOn: following,
    suggested,
    suggestedLists,
    again,
    report,
    securityLists,
    previewError,
    ownComputer,
    claudeWaits,
    teamSizes,
    testWriters,
    lessons,
    addProject,
}: Props) {
    const { id: chosen } = useChoice();
    const [projectId, setProjectId] = useState<number | undefined>(
        preview.project_id ?? projects.find((project) => project.id === chosen)?.id ?? projects[0]?.id,
    );
    const project = projects.find((candidate) => candidate.id === projectId);
    const system = projectId === undefined ? undefined : systems[projectId];
    const [picked, setPicked] = useState<Provider | null>(preview.provider);
    // Whoever has a system of their own keeps their tasks there.
    const provider: Provider =
        picked && (picked !== 'own_system' || system) ? picked : system ? 'own_system' : 'github';
    const trackers = [...(system ? [{ value: 'own_system' as const, name: system.name }] : []), ...providers];
    const tracker = providers.find((one) => one.value === provider);
    const [reference, setReference] = useState(preview.reference ?? '');
    const fromTicket = ticket !== null;
    // It was written for one project, so it goes when another is picked.
    const followOn = projectId === preview.project_id ? following : null;
    const suggestion = projectId === preview.project_id ? suggested : null;
    const before = projectId === preview.project_id ? again : null;
    const reported = projectId === preview.project_id ? report : null;
    const kept = useMarks(reported?.run ?? 0);
    const marks = reported ? kept : none;
    const noted =
        marks.more.trim() !== '' || (reported?.points.some(({ number }) => marks.notes[number]?.trim()) ?? false);
    const written = followOn ?? suggestion ?? before?.task ?? (reported && taskOf(reported, marks));
    const opened = useDraft('run');
    const draft = opened && !fromTicket && opened.fields.project_id === projectId ? opened.fields : null;
    const [mode, setMode] = useState<string>(draft?.mode ?? again?.mode ?? 'build');
    const [typed, setTyped] = useState<string | null>(null);
    const most = projectId === undefined ? 1 : (teamSizes[projectId] ?? 1);
    const writer = projectId === undefined ? undefined : testWriters[projectId];
    const told = projectId === undefined ? [] : (lessons[projectId] ?? []);

    const loadTicket = (reference: string) =>
        router.get(
            '/runs/create',
            { project_id: projectId, provider, reference },
            {
                preserveState: true,
                preserveScroll: true,
                // A list of tasks can be long, and what one says stands under it.
                onSuccess: () => {
                    const still = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
                    document
                        .getElementById('ticket-read')
                        ?.scrollIntoView({ behavior: still ? 'auto' : 'smooth', block: 'start' });
                },
            },
        );

    if (projects.length === 0) {
        return (
            <Layout title="Start a run">
                <div className="rounded-xl border border-dashed border-rule bg-white p-8 text-center text-muted">
                    {addProject === null ? (
                        <p>
                            You have no projects you can start runs on. Add one with{' '}
                            <code className="font-mono">tollgate:project</code>.
                        </p>
                    ) : (
                        <>
                            <p>A run needs a project to work on.</p>
                            <Link
                                href={`/organizations/${addProject}/projects/create`}
                                className="mt-4 inline-flex items-center gap-1.5 rounded-lg bg-sign px-4 py-2 text-sm font-medium text-white hover:bg-sign-deep"
                            >
                                <Icon name="folder" />
                                Add a project
                            </Link>
                        </>
                    )}
                </div>
            </Layout>
        );
    }

    return (
        <Layout title="Start a run">
            <p className="text-sm text-muted">
                <Link href="/runs" className="hover:underline">
                    Runs
                </Link>{' '}
                / new
            </p>
            <h1 className="mt-1 text-2xl font-semibold">Start a run</h1>
            <p className="mt-1 mb-6 text-sm text-muted">
                Give the agent a ticket or a task. It works on a copy under your rules, Tollgate checks the result
                itself, and nothing is delivered until a person approves the exact change.
            </p>

            {/* The task that is tried again, or comes from a report, is already there. */}
            {!before && !reported && (
                <Section title="From a ticket">
                    <div className="space-y-4 rounded-xl border border-rule bg-white p-4 shadow-sm">
                        <div>
                            <p className="mb-1.5 text-sm" id="tracker-label">
                                Tracker
                            </p>
                            <div className="flex flex-wrap gap-2" role="group" aria-labelledby="tracker-label">
                                {trackers.map((p) => (
                                    <button
                                        key={p.value}
                                        type="button"
                                        onClick={() => setPicked(p.value)}
                                        aria-pressed={provider === p.value}
                                        className={`flex items-center gap-2 rounded-lg border px-3 py-2 text-sm ${
                                            provider === p.value
                                                ? 'border-sign bg-tint font-medium text-sign'
                                                : 'border-rule hover:bg-paper'
                                        }`}
                                    >
                                        <Logo service={p.value} name={p.name} bare size="size-4" />
                                        {p.name}
                                    </button>
                                ))}
                            </div>
                        </div>
                        <div className="flex flex-wrap items-end gap-3">
                            <div>
                                <label htmlFor="preview_project" className="mb-1 block text-sm">
                                    Project
                                </label>
                                <select
                                    id="preview_project"
                                    value={projectId}
                                    onChange={(e) => setProjectId(Number(e.target.value))}
                                    className="rounded-lg border border-rule px-3 py-2"
                                >
                                    {projects.map((project) => (
                                        <option key={project.id} value={project.id}>
                                            {project.name}
                                        </option>
                                    ))}
                                </select>
                            </div>
                            {tracker && (
                                <>
                                    <div className="grow">
                                        <label htmlFor="reference" className="mb-1 block text-sm">
                                            {tracker.label}
                                        </label>
                                        <div className="flex items-center gap-2 rounded-lg border border-rule px-3 focus-within:border-sign">
                                            <Icon name="ticket" className="size-4 text-muted" />
                                            <input
                                                id="reference"
                                                value={reference}
                                                onChange={(e) => setReference(e.target.value)}
                                                placeholder={tracker.example}
                                                className="w-full py-2 font-mono outline-none"
                                            />
                                        </div>
                                    </div>
                                    <button
                                        type="button"
                                        onClick={() => loadTicket(reference)}
                                        className="flex items-center gap-1.5 rounded-lg border border-rule px-4 py-2 hover:bg-paper"
                                    >
                                        Load ticket
                                        <Icon name="arrow" className="size-4" />
                                    </button>
                                </>
                            )}
                        </div>
                        {provider === 'own_system' && system && projectId !== undefined && (
                            <TaskPicker
                                key={system.name}
                                project={projectId}
                                system={system}
                                chosen={ticket?.provider === 'own_system' ? ticket.reference : null}
                                pick={loadTicket}
                            />
                        )}
                    </div>
                    {previewError && <p className="mt-2 text-sm text-stop">{previewError}</p>}
                </Section>
            )}

            {ticket && (
                <Section title="What the agent will read">
                    <div id="ticket-read" className="scroll-mt-24 rounded-xl border border-rule bg-white p-4 shadow-sm">
                        <p className="mb-2 flex items-center gap-2 text-sm text-muted">
                            <Logo service={ticket.provider} name={ticket.provider} bare size="size-4" />
                            <a href={ticket.url} className="text-sign hover:underline" target="_blank" rel="noreferrer">
                                {ticket.reference}
                            </a>
                            {ticket.author && <> · opened by {ticket.author}</>}
                        </p>
                        <pre className="font-sans text-sm whitespace-pre-wrap">{agentText}</pre>
                    </div>
                    {ticket.hidden.length > 0 && <HiddenText items={ticket.hidden} />}
                </Section>
            )}

            {before && !draft && <Again {...before} />}
            {reported && !draft && <FromPoints picked={reported} noted={noted} />}
            {reported && reported.hidden.length > 0 && (
                <div className="mb-4">
                    <HiddenText items={reported.hidden} subject="report" />
                </div>
            )}
            {written && !before && !reported && !draft && (
                <p className="mb-4 flex items-start gap-2 rounded-lg border border-sign/30 bg-tint px-4 py-3 text-sm">
                    <Icon name={followOn ? 'chain' : 'structure'} className="mt-0.5 size-4 shrink-0 text-sign" />
                    Tollgate wrote this task for {project?.name} from the {followOn ? 'change' : 'suggestion'} you came
                    from. Read it and change what you like before you start.
                </p>
            )}
            {draft && <DraftNote next="Read the task, pick the agent, then press Start run." />}
            <Form
                key={draft ? 'drafted' : written ? 'written' : 'empty'}
                action="/runs"
                method="post"
                className="rounded-xl border border-rule bg-white p-5 shadow-sm"
                onSuccess={() => reported && forget(reported.run)}
            >
                {({ errors, processing }) => (
                    <>
                        <input type="hidden" name="project_id" value={projectId ?? ''} />
                        {fromTicket ? (
                            <>
                                <input type="hidden" name="ticket_provider" value={ticket.provider} />
                                <input type="hidden" name="ticket_reference" value={ticket.reference} />
                                <input type="hidden" name="ticket_digest" value={ticket.digest} />
                            </>
                        ) : (
                            <>
                                <label htmlFor="ticket" className="mb-1 block text-sm font-medium">
                                    {reported
                                        ? 'The task and your notes'
                                        : before
                                          ? 'The task'
                                          : 'Or describe the task'}
                                </label>
                                <textarea
                                    id="ticket"
                                    name="ticket"
                                    dir="auto"
                                    rows={written ? 14 : 6}
                                    placeholder="What should the agent do?"
                                    defaultValue={draft?.task ?? written ?? undefined}
                                    onChange={(event) => setTyped(event.target.value)}
                                    className="mb-1 w-full rounded-lg border border-rule p-3 text-sm"
                                />
                            </>
                        )}
                        {preview.again && projectId === preview.project_id && (
                            <input type="hidden" name="again" value={preview.again} />
                        )}
                        {reported && (
                            <>
                                <input type="hidden" name="report" value={reported.run} />
                                <input type="hidden" name="points" value={preview.points ?? ''} />
                            </>
                        )}
                        {suggestion && preview.suggestion && !fromTicket && (
                            <input type="hidden" name="suggestion" value={preview.suggestion} />
                        )}
                        {followOn && preview.after && (
                            <label className="mt-3 flex items-start gap-2 rounded-lg bg-paper p-3 text-sm">
                                <input
                                    type="checkbox"
                                    name="follows"
                                    value={preview.after}
                                    defaultChecked
                                    className="mt-1"
                                />
                                <span>
                                    <span className="font-medium">Merge it after run #{preview.after}</span>
                                    <span className="block text-muted">
                                        Tollgate’s check on this change’s pull request waits until that change is
                                        merged.
                                    </span>
                                </span>
                            </label>
                        )}
                        {errors.follows && <p className="text-sm text-stop">{errors.follows}</p>}
                        {errors.ticket && <p className="text-sm text-stop">{errors.ticket}</p>}
                        {errors.ticket_reference && <p className="text-sm text-stop">{errors.ticket_reference}</p>}

                        <fieldset className="mt-5">
                            <legend className="mb-2 text-sm font-medium">Mode</legend>
                            <div className="grid gap-2 sm:grid-cols-3">
                                {modes.map((mode) => (
                                    <Choice
                                        key={mode.value}
                                        name="mode"
                                        value={mode.value}
                                        defaultChecked={mode.value === (draft?.mode ?? 'build')}
                                        mark={<IconTile name={mode.icon} />}
                                        label={mode.label}
                                        note={mode.note}
                                        onPick={() => setMode(mode.value)}
                                    />
                                ))}
                            </div>
                        </fieldset>

                        {mode !== 'analyze' && (
                            <SecurityPicker
                                key={projectId}
                                lists={securityLists}
                                text={fromTicket ? (agentText ?? '') : (typed ?? draft?.task ?? written ?? '')}
                                sure={suggestion ? suggestedLists : []}
                            />
                        )}
                        {errors.security && <p className="mt-1 text-sm text-stop">{errors.security}</p>}

                        {mode !== 'analyze' && (
                            <Workers key={`${most}-${draft?.team}`} most={most} asked={draft?.team} />
                        )}

                        {mode !== 'analyze' && writer && (
                            <TestsFirst
                                key={`tests-${projectId}-${draft?.tests_first}`}
                                writer={writer}
                                asked={draft?.tests_first}
                            />
                        )}

                        <fieldset className="mt-5">
                            <legend className="mb-2 text-sm font-medium">Agent</legend>
                            <AgentPicker
                                key={projectId}
                                ownComputer={projectId !== undefined && ownComputer.includes(projectId)}
                                command={project === undefined || project.agent_command.length > 0}
                            >
                                <HowItRuns waits={claudeWaits} reports={mode === 'analyze'} />
                            </AgentPicker>
                        </fieldset>

                        <div className="mt-5 max-w-sm">
                            <label htmlFor="base_ref" className="mb-1 block text-sm font-medium">
                                Start from
                            </label>
                            <div className="flex items-center gap-2 rounded-lg border border-rule px-3 focus-within:border-sign">
                                <Icon name="branch" className="size-4 text-muted" />
                                <input
                                    key={projectId}
                                    id="base_ref"
                                    name="base_ref"
                                    defaultValue={project?.default_branch}
                                    placeholder={project?.default_branch}
                                    aria-describedby="base_ref-help"
                                    className="w-full py-2 font-mono outline-none"
                                />
                            </div>
                            <p id="base_ref-help" className="mt-1 text-xs text-muted">
                                The branch of {project?.name}. Change it only to start from another one.
                            </p>
                        </div>
                        {Object.entries(errors)
                            .filter(([field]) => ['mode', 'agent', 'team', 'base_ref', 'project_id'].includes(field))
                            .map(([field, message]) => (
                                <p key={field} className="mt-1 text-sm text-stop">
                                    {message}
                                </p>
                            ))}

                        <label className="mt-4 flex items-start gap-2 text-sm">
                            <input type="checkbox" name="acknowledge_hidden" value="1" className="mt-1" />
                            <span>
                                I have read any hidden text shown above. It is removed before the agent reads the
                                ticket.
                            </span>
                        </label>
                        {errors.acknowledge_hidden && (
                            <p className="mt-1 text-sm text-stop">{errors.acknowledge_hidden}</p>
                        )}

                        {told.length > 0 && (
                            <div className="mt-5">
                                <ToldList
                                    told={told}
                                    says={`The agent starts with ${lessonsOf(told.length)} from earlier runs`}
                                />
                            </div>
                        )}

                        <button
                            type="submit"
                            disabled={processing}
                            className="mt-5 flex items-center gap-2 rounded-lg bg-sign px-5 py-2.5 font-medium text-white shadow-sm hover:bg-sign-deep disabled:opacity-60"
                        >
                            <Icon name="runs" />
                            Start run
                        </button>
                    </>
                )}
            </Form>
        </Layout>
    );
}

export function HiddenText({ items, subject = 'ticket' }: { items: string[]; subject?: string }) {
    return (
        <div role="alert" className="mt-3 rounded-lg border-2 border-stop/50 bg-stop/5 p-4">
            <p className="font-semibold text-stop">This {subject} contains text a reader would not see</p>
            <p className="mt-1 text-sm text-muted">
                Hidden text is a common way to slip instructions to an agent. Tollgate removes it, but read it: it may
                tell you who is trying what.
            </p>
            <ul className="mt-2 list-disc pl-5 font-mono text-xs">
                {items.map((item, index) => (
                    <li key={index}>{item}</li>
                ))}
            </ul>
        </div>
    );
}
