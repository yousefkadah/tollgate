import { Form } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import type { AgentRun, Team } from '../../types';
import CommandBox from '../CommandBox';
import { Said } from '../Said';
import { StopRun } from '../StopRun';
import { LidOpen, OnBattery } from '../checks/ChecksUnderWay';
import { Icon, type IconName } from '../icons';
import { Logo } from '../logos';
import { lasting } from '../map/LoopScene';
import { ago } from '../progress';
import { AtWork, Changed } from './AtWork';
import {
    type Claude,
    type OwnComputer,
    type State,
    type Stopped,
    asksFor,
    heading,
    instructed,
    kept,
    startsHere,
    stateOf,
} from './words';

const primary =
    'flex items-center justify-center gap-2 rounded-lg bg-sign px-5 py-2.5 font-medium text-white shadow-sm hover:bg-sign-deep disabled:opacity-60';
const secondary = 'rounded-lg border border-rule bg-white px-4 py-2.5 hover:bg-paper disabled:opacity-60';

/** The run waits for the Claude Code of whoever started it, or that is at work on it. */
export function OnTheirComputer({
    standing,
    run,
    requester,
    canStop,
    team,
    week,
    lidOpen,
    battery,
}: {
    standing: OwnComputer;
    run: AgentRun;
    requester: string;
    canStop: boolean;
    team: Team | null;
    /** How much of their Claude week the person reading this used, and how much of it agents may. */
    week: { used_percent: number | null; limit_percent: number | null } | null;
    lidOpen: boolean;
    battery: number | null;
}) {
    const { claude, command } = standing;
    const state = stateOf(standing);
    const reports = run.mode === 'analyze';
    const { title, text } = heading(standing, requester, { team: team?.led ?? false, reports });
    const open = state === 'working' || state === 'terminal';
    const stopped = state === 'stopped' ? (claude?.stopped ?? null) : null;
    const since = claude?.at_work?.since;
    const yours = command !== null;
    const here = startsHere(claude);
    const ask = yours && claude?.may_start && !open && (
        <Ask run={run} state={state} stopped={stopped} claude={claude} team={team} week={week} />
    );
    return (
        <section
            aria-labelledby="own-computer"
            className={`@container mb-6 overflow-hidden rounded-xl border bg-white shadow-sm ${
                open || !yours ? 'border-live/60' : 'border-amber ring-4 ring-amber/15'
            }`}
        >
            <header className="flex flex-wrap items-center gap-x-4 gap-y-3 p-4 sm:p-5">
                <Logo service="claude" name="Claude Code" size="size-11" />
                <div className="min-w-44 flex-1">
                    <h2 id="own-computer" className="scroll-mt-20 text-lg leading-snug font-semibold break-words">
                        {title}
                    </h2>
                    <p className="mt-0.5 text-sm break-words text-muted">{text}</p>
                </div>
                {state === 'working' ? (
                    <div className="flex items-center gap-3">
                        {since && <span className="text-sm text-muted tabular-nums">{lasting(since)}</span>}
                        {!claude?.at_work?.stopping && <Stop runId={run.id} />}
                    </div>
                ) : (
                    !open && (
                        <p className="flex items-center gap-1.5 rounded-full bg-tint px-3 py-1 text-xs font-medium text-sign">
                            <Icon name="clock" className="size-3.5" />
                            {stopped ? `Stopped ${ago(stopped.at)}` : waits(standing.waits_until)}
                        </p>
                    )
                )}
            </header>

            {claude?.at_work && claude.at_work.agents.length > 0 && <AtWork agents={claude.at_work.agents} />}
            {state === 'working' && lidOpen && (
                <ul className="space-y-2 border-t border-rule bg-paper/50 px-4 py-3 text-sm sm:px-5">
                    {battery !== null && <OnBattery percent={battery} what="Claude Code stops" />}
                    <LidOpen what="Claude Code stands" />
                </ul>
            )}

            {(!open || canStop) && state !== 'working' && (
                <div className="space-y-5 border-t border-rule p-4 sm:p-5">
                    {yours && state === 'new' && <WhyItIsHere run={run} />}
                    {stopped && <WhatItLeft stopped={stopped} />}
                    {here && ask}
                    {yours && (
                        <InTerminal command={command} state={state} team={team} reports={reports} instead={here} />
                    )}
                    {!here && ask && <Folded says="Let it work by itself instead">{ask}</Folded>}
                    {yours && claude?.why_not && !open && (
                        <p className="text-xs break-words text-muted">
                            Tollgate can’t start it for you from this page. {claude.why_not}
                        </p>
                    )}
                    {canStop && <GiveUp runId={run.id} />}
                </div>
            )}
        </section>
    );
}

const waits = (until: string) =>
    `Waits until ${new Date(until).toLocaleDateString(undefined, { dateStyle: 'medium' })}`;

function Stop({ runId }: { runId: number }) {
    return (
        <Form action={`/runs/${runId}/claude`} method="delete" options={{ preserveScroll: true }}>
            {({ errors, processing }) => (
                <>
                    <button
                        type="submit"
                        disabled={processing}
                        className="flex items-center gap-1.5 rounded-lg border border-rule bg-white px-3 py-1.5 text-sm font-medium hover:bg-paper disabled:opacity-60"
                    >
                        <Icon name="stop" className="size-4" />
                        Stop
                    </button>
                    {errors.claude && <p className="mt-1 text-sm text-stop">{errors.claude}</p>}
                </>
            )}
        </Form>
    );
}

const Because = ({ icon, children }: { icon: IconName; children: ReactNode }) => (
    <p className="flex items-start gap-2 rounded-lg bg-amber/20 p-3 text-sm">
        <Icon name={icon} className="mt-0.5 size-4 shrink-0" />
        <span className="min-w-0">{children}</span>
    </p>
);

/** What had Tollgate prepare a run that nobody asked for. */
function WhyItIsHere({ run }: { run: AgentRun }) {
    switch (run.by_itself) {
        case 'failed_checks':
            return (
                <Because icon="retry">
                    The last attempt failed its checks, so Tollgate prepared this one. Claude Code is told what failed.
                </Because>
            );
        case 'answered_request':
            return (
                <Because icon="branch">
                    The change’s pull request was answered, so Tollgate prepared this attempt. Claude Code is told which
                    checks failed and what your team wrote.
                </Because>
            );
        case 'marked_ticket':
            return (
                <div className="rounded-lg bg-amber/20 p-3 text-sm">
                    <p className="flex items-start gap-2 font-medium">
                        <Icon name="ticket" className="mt-0.5 size-4 shrink-0" />A marked ticket became this run. Read
                        it before Claude Code does:
                    </p>
                    <p className="mt-2 max-h-60 overflow-y-auto rounded-md bg-white p-3 break-words whitespace-pre-wrap">
                        {run.ticket}
                    </p>
                </div>
            );
        default:
            return null;
    }
}

/** What it leaves: the files it changed, those the rules refuse, and its last words. */
function WhatItLeft({ stopped }: { stopped: Stopped }) {
    const refused = stopped.why === 'refused' ? (stopped.detail?.split('\n') ?? []) : [];
    const changed = refused.length === 0 ? stopped.changed : [];
    if (refused.length === 0 && changed.length === 0 && !stopped.said) return null;
    return (
        <div className="space-y-4 text-sm">
            {changed.length > 0 && (
                <div className="space-y-2">
                    <p className="font-medium">{kept(changed.length)}</p>
                    <Changed files={changed} />
                </div>
            )}
            {refused.length > 0 && (
                <ul className="space-y-1 rounded-lg bg-stop/5 p-3">
                    {refused.map((line) => (
                        <li key={line} className="flex items-start gap-2">
                            <Icon name="lock" className="mt-0.5 size-4 shrink-0 text-stop" />
                            <span className="min-w-0 break-words">{line}</span>
                        </li>
                    ))}
                </ul>
            )}
            {stopped.said && (
                <div>
                    <p className="font-medium">What it said last</p>
                    <div className="mt-1.5 max-h-60 overflow-y-auto rounded-lg bg-paper p-3">
                        <Said text={stopped.said} />
                    </div>
                </div>
            )}
        </div>
    );
}

/** Starts it, or has it go on: with what its person adds to the task, and with what it may do. */
function Ask({
    run,
    state,
    stopped,
    claude,
    team,
    week,
}: {
    run: AgentRun;
    state: State;
    stopped: Stopped | null;
    claude: Claude;
    team: Team | null;
    week: { used_percent: number | null; limit_percent: number | null } | null;
}) {
    const [afresh, setAfresh] = useState(false);
    const { notes } = claude;
    const again = state !== 'new';
    // It leaves nothing to go on from, so it starts from the task each time.
    const reports = run.mode === 'analyze';
    const used = week?.used_percent ?? null;
    const limit = week?.limit_percent ?? null;
    return (
        <Form action={`/runs/${run.id}/claude`} method="post" options={{ preserveScroll: true }}>
            {({ errors, processing }) => (
                <>
                    {!again && <WhatItMayDo claude={claude} team={team} reports={reports} />}
                    {notes.length > 0 && (
                        <div className="mb-4 text-sm">
                            <p className="font-medium">You told it already</p>
                            <ul className="mt-1.5 max-h-48 space-y-2 overflow-y-auto">
                                {notes.map((note, index) => (
                                    <li
                                        key={index}
                                        className="border-l-2 border-rule pl-3 break-words whitespace-pre-wrap"
                                    >
                                        {note}
                                    </li>
                                ))}
                            </ul>
                        </div>
                    )}
                    <label htmlFor="claude-note" className="block text-sm font-medium">
                        {asksFor(stopped)}
                    </label>
                    <textarea
                        id="claude-note"
                        name="note"
                        rows={2}
                        maxLength={4000}
                        placeholder={`It is told this with the task.${stopped?.why === 'nothing' ? '' : ' You can leave it empty.'}`}
                        className="mt-1.5 block w-full rounded-lg border border-rule p-3 text-sm"
                    />
                    {errors.note && <p className="mt-1 text-sm text-stop">{errors.note}</p>}
                    {afresh && (
                        <p className="mt-3 text-sm">
                            <input type="hidden" name="afresh" value="1" />
                            What it did so far is thrown away, and it starts from the task again.
                        </p>
                    )}
                    <div className="mt-3 flex flex-wrap items-center gap-x-3 gap-y-2 text-sm">
                        <button type="submit" disabled={processing} className={`${primary} grow @md:grow-0`}>
                            <Icon name={afresh ? 'retry' : 'runs'} />
                            {afresh
                                ? 'Throw it away and start over'
                                : again && !reports
                                  ? 'Go on'
                                  : again
                                    ? 'Start it again'
                                    : 'Start Claude Code'}
                        </button>
                        {again && !reports && (
                            <button
                                type="button"
                                disabled={processing}
                                onClick={() => setAfresh(!afresh)}
                                className={secondary}
                            >
                                {afresh ? 'Keep it' : 'Start over'}
                            </button>
                        )}
                        {used !== null && (
                            <p className="min-w-0 basis-52 text-muted">
                                {used}% of your Claude week is used.
                                {limit !== null && ` It stops at ${limit}%, as you set it.`}
                            </p>
                        )}
                    </div>
                    {errors.claude && (
                        <p role="alert" className="mt-3 rounded-lg bg-stop/10 p-3 text-sm break-words text-stop">
                            {errors.claude}
                        </p>
                    )}
                </>
            )}
        </Form>
    );
}

/** What pressing the button lets happen, before anyone does. */
function WhatItMayDo({ claude, team, reports }: { claude: Claude; team: Team | null; reports: boolean }) {
    const told = instructed(claude, team !== null);
    const instructions = told ? [{ icon: 'megaphone' as const, says: told }] : [];
    const facts: { icon: IconName; says: string }[] = reports
        ? [
              { icon: 'analyze', says: 'It reads files, in its own copy of your project.' },
              ...instructions,
              { icon: 'blocked', says: 'It can’t change files or run commands.' },
              { icon: 'check', says: 'Its report comes to this page.' },
          ]
        : [
              {
                  icon: 'edit',
                  says: !team
                      ? 'It reads and changes files, in its own copy of your project.'
                      : team.led
                        ? `One agent plans who does what${team.see_first ? ', and you read the plan' : ''}. Then several work at the same time, each in its own copy.`
                        : 'One agent writes the tests first. Then another writes the code. Each has its own copy of your project.',
              },
              ...instructions,
              { icon: 'blocked', says: 'It can’t run commands. Tollgate runs your checks once it is done.' },
              { icon: 'check', says: 'You see the change before it goes anywhere.' },
          ];
    return (
        <ul className="mb-5 space-y-2 text-sm">
            {facts.map(({ icon, says }) => (
                <li key={says} className="flex items-start gap-2.5">
                    <Icon name={icon} className="mt-0.5 size-4 shrink-0 text-sign" />
                    <span className="min-w-0 break-words">{says}</span>
                </li>
            ))}
        </ul>
    );
}

/** The command that opens Claude Code in a terminal: folded away where the page can start it. */
function InTerminal({
    command,
    state,
    team,
    reports,
    instead,
}: {
    command: string;
    state: State;
    team: Team | null;
    reports: boolean;
    instead: boolean;
}) {
    const shown = (
        <>
            <CommandBox command={command} />
            <p className="mt-2 text-xs text-muted">
                {reports
                    ? 'Claude Code reads the code by itself there, and changes nothing. Its report comes to this page.'
                    : team && !team.led
                      ? 'First Claude Code writes the tests by itself, where it can read and edit files in its own copy and can run nothing. Then it opens for you, and you write the code with it. It asks whether you trust the folder, which is a copy of your project outside Tollgate’s sandbox, so read what it asks to do before you allow it.'
                      : team
                        ? 'One command does it all: it plans, shows you the plan, and runs the agents at the same time. The agents can read and edit files in their own copy, and can run nothing. Stopped halfway? The same command goes on where it was.'
                        : state === 'new'
                          ? 'You talk with it while it works, and leave with /exit when it is done. Claude Code first asks whether you trust the folder, which is a copy of your project. It runs outside Tollgate’s sandbox, so read what it asks to do before you allow it.'
                          : 'Closed the terminal? Your work is kept. The same command hands it over, or goes on where you were.'}
            </p>
        </>
    );
    if (state === 'terminal') return <Folded says="Closed the terminal?">{shown}</Folded>;
    if (!instead) return <div>{shown}</div>;
    return (
        <Folded says={reports ? 'Start it in a terminal instead' : 'Work with it in a terminal instead'}>
            {shown}
        </Folded>
    );
}

const Folded = ({ says, children }: { says: string; children: ReactNode }) => (
    <details className="text-sm">
        <summary className="cursor-pointer font-medium hover:text-sign">{says}</summary>
        <div className="mt-3">{children}</div>
    </details>
);

function GiveUp({ runId }: { runId: number }) {
    const [asking, setAsking] = useState(false);
    return (
        <div className="text-sm">
            {asking ? (
                <StopRun
                    runId={runId}
                    says="The run ends and what was done in it is deleted."
                    stop="Give it up"
                    keep="Keep it"
                    onKeep={() => setAsking(false)}
                />
            ) : (
                <button
                    type="button"
                    onClick={() => setAsking(true)}
                    className="rounded-lg border border-rule bg-white px-3 py-1.5 text-stop hover:bg-paper"
                >
                    Give the run up
                </button>
            )}
        </div>
    );
}
