import { Form, Link, usePage, usePoll } from '@inertiajs/react';
import { type ReactNode, useEffect, useMemo, useState } from 'react';

import CommandBox from '../../components/CommandBox';
import StillNeeded from '../../components/approval/StillNeeded';
import { lastIsYours } from '../../components/approval/needed';
import Changes from '../../components/changes/Changes';
import ChangeSet, { type ChangeInSet } from '../../components/changes/ChangeSet';
import { SeverityBadge, notesOf } from '../../components/changes/Findings';
import type { GoTo } from '../../components/changes/Guide';
import OutsideChecks from '../../components/changes/OutsideChecks';
import { Text } from '../../components/changes/Text';
import UsedBy, { type UsingProject } from '../../components/changes/UsedBy';
import { readPatch } from '../../components/changes/patch';
import { hostNames } from '../../components/map/LoopScene';
import DraftNote from '../../components/helper/DraftNote';
import { draftSent, useDraft } from '../../components/helper/store';
import Layout, { Badge, Hash, Section } from '../../components/Layout';
import { ChecksUnderWay, LidOpen, OnBattery } from '../../components/checks/ChecksUnderWay';
import { type Checking, left } from '../../components/checks/words';
import { RunMap } from '../../components/map/RunMap';
import { Stepper, type StepperItem, groupOf, stepDetail, whereItIs } from '../../components/progress';
import { type Role, aRole } from '../../components/people/roles';
import { BeforeAndAfter } from '../../components/proof/BeforeAndAfter';
import type { RunProof } from '../../components/proof/words';
import { kindPaths } from '../../components/proposals';
import { LessonsOnRun } from '../../components/lessons/OnRun';
import type { RunLessons } from '../../components/lessons/types';
import { Looks, SecurityOnRun, lookAt } from '../../components/security/OnRun';
import { type Point, type RunSecurity, fixes } from '../../components/security/types';
import { Looking, WhatIsLeft } from '../../components/takeHome/WhatIsLeft';
import type { Home } from '../../components/takeHome/way';
import { PartNote, TeamCard } from '../../components/teams/TeamCard';
import { TestsProof } from '../../components/teams/TestsProof';
import { coders, isDone } from '../../components/teams/plan';
import type {
    AgentRun,
    AttemptBefore,
    Audit,
    ChallengerDraw,
    GatewayRequest,
    GuidePlace,
    LoopRules,
    NeededApproval,
    PartOf,
    PlannedPart,
    Project,
    RequestAnswers,
    Review,
    Risk,
    RunEvent,
    RunStep,
    SharedProps,
    ShownGuide,
    Team,
    TeamPart,
    TeamPlan,
    Verdict,
} from '../../types';
import { Icon, type IconName } from '../../components/icons';
import { Logo, agentLogos } from '../../components/logos';
import { OWN_COMPUTER, agentLabels } from '../../components/rules/summary';
import { tokens, UsageBar } from '../../components/tokens';
import { ProjectLink } from '../../components/projects/Mark';
import { HiddenText } from './Create';

interface RuleRef {
    id: number;
    number: number;
    set: string;
    level: string;
    fingerprint: string;
}

interface ApprovalRow {
    id: number;
    candidate_hash: string;
    created_at: string | null;
    approver: { id: number; name: string } | null;
}

/** One attempt at the change, first to latest. */
interface AttemptRow {
    id: number;
    number: number;
    status: AgentRun['status'];
    /** The notes this attempt answers, and who wrote them. */
    notes: string | null;
    by: string | null;
    /** Why Tollgate started this attempt by itself, if it did. */
    by_itself: AgentRun['by_itself'];
    /** What this attempt was told about the previous one's failed checks. */
    failed_checks: string | null;
    at: string | null;
}

interface Props {
    run: AgentRun;
    project: Project;
    requester: { id: number; name: string };
    events: RunEvent[];
    approvals: ApprovalRow[];
    rules: RuleRef[];
    patch: string | null;
    code: string | null;
    /** Whether the change comes to this person once it is ready. */
    mayDecide: boolean;
    canApprove: boolean;
    canDecline: boolean;
    canSendBack: boolean;
    canStop: boolean;
    attempts: { max: number; list: AttemptRow[]; not_retried: string | null };
    /** Who declined the change and why, once someone has. */
    declined: { by: string | null; reason: string; at: string | null } | null;
    approvedByYou: boolean;
    stillNeeded: NeededApproval[];
    gateway: GatewayRequest[];
    /** What the agent used of its requester's own plan, when that pays. */
    planTokens: number | null;
    /** Set while the run waits for its requester to run Claude Code themselves. */
    ownComputer: OwnComputer | null;
    /** How far the required checks are, while they run. */
    checking: Checking | null;
    /** Whether the run works on a Mac whose lid has to stay open meanwhile. */
    lidOpen: boolean;
    /** How full this computer's battery is, in percent, while the run works here on it. */
    battery: number | null;
    /** Whether the run studied how projects are built. */
    study: boolean;
    /** How far a delivered change is in the folder it was made for. Missing while Git looks there. */
    home?: Home | null;
    /** The last attempt at this change that made one, from the same source. */
    before: AttemptBefore | null;
    /** An agent's explanation of the change, or how to get one. */
    changeGuide: ShownGuide | null;
    /** The bug its task tells of on the old code and on the new, or how to see that. */
    proof: RunProof | null;
    usedBy: UsingProject[];
    changeSet: ChangeInSet[];
    mayLetGo: boolean;
    steps: RunStep[];
    /** The loop the run's rules set, unless they can't be read any more. */
    loopRules: LoopRules | null;
    /** The agents that share the task, when several do. */
    team: Team | null;
    /** Which part of a team's task this is, when it is one. */
    part: PartOf | null;
    /** The security lists it is about, and what a check of its change said. */
    security: RunSecurity | null;
    /** What its agents were told by earlier runs, and what they leave for later ones. */
    lessons: RunLessons;
    /** How much of their Claude week the person reading this used, when it pays for the run. */
    week: { used_percent: number | null; limit_percent: number | null } | null;
}

interface OwnComputer {
    /** What the requester types in a terminal; null for anyone else. */
    command: string | null;
    opened_at: string | null;
    waits_until: string;
}

/** How often the page refreshes while the run is in progress. */
const REFRESH_MS = 3000;

/** The team with the plan as somebody changes it, while no agent has started. */
function asDrafted(team: Team, draft: TeamPlan | null): Team {
    if (!draft) return team;
    const nobody: Omit<TeamPart, keyof PlannedPart> = {
        state: 'later',
        run: null,
        since: null,
        until: null,
        files: null,
        said: null,
        failure: null,
        spent_cents: null,
    };
    return { ...team, plan: { ...draft, parts: draft.parts.map((part) => ({ ...part, ...nobody })) } };
}

/** The most model calls the server sends. */
const MOST_CALLS = 200;

export default function Show({
    run,
    project,
    requester,
    events,
    approvals,
    rules,
    patch,
    code,
    mayDecide,
    canApprove,
    canDecline,
    canSendBack,
    canStop,
    attempts,
    declined,
    approvedByYou,
    stillNeeded,
    gateway,
    planTokens,
    ownComputer,
    checking,
    lidOpen,
    battery,
    home,
    before,
    changeGuide,
    proof,
    usedBy,
    changeSet,
    mayLetGo,
    steps,
    study,
    loopRules,
    week,
    team,
    part,
    lessons,
    security,
}: Props) {
    const { auth } = usePage<SharedProps>().props;
    const [title, ...rest] = run.ticket.trim().split('\n');
    const details = rest.join('\n').trim();
    const next = attempts.list.find((attempt) => attempt.number === run.attempt + 1);
    const live = groupOf[run.status] === 'in_progress';
    const beforeAndAfter = proof && <BeforeAndAfter proof={proof} live={live} />;
    const [stopping, setStopping] = useState(false);
    // The road shows the plan as this person changes it, until somebody starts one.
    const [draft, setDraft] = useState<TeamPlan | null>(null);
    const changedPlan = run.status === 'awaiting_plan' && team?.can_start ? draft : null;
    const files = useMemo(() => (patch ? readPatch(patch) : []), [patch]);
    const reviews = run.review?.risk?.reviews;
    const notes = useMemo(() => notesOf(reviews ?? []), [reviews]);
    const [place, setPlace] = useState<{ at: GuidePlace } | null>(null);
    const goTo = (at: GuidePlace) => (files.some((file) => file.path === at.path) ? () => setPlace({ at }) : null);
    const handedOverHere = run.agent === OWN_COMPUTER && requester.id === auth.user?.id;
    const { start, stop } = usePoll(REFRESH_MS, {}, { autoStart: false });
    useEffect(() => {
        if (live) start();
        else stop();
        return stop;
    }, [live, start, stop]);

    return (
        <Layout title={`Run #${run.id}`}>
            <div className="mb-6 flex flex-wrap items-start justify-between gap-4">
                <div>
                    <p className="text-sm text-muted">
                        <Link href="/runs" className="hover:underline">
                            Runs
                        </Link>{' '}
                        / #{run.id}
                    </p>
                    <h1 className="mt-1 text-2xl font-semibold break-words">
                        {part?.title ?? run.ticket_source?.title ?? title}
                    </h1>
                    <p className="mt-2">
                        <ProjectLink id={project.id} name={project.name} />
                    </p>
                    {!run.ticket_source && details && (
                        <details className="mt-1 text-sm">
                            <summary className="cursor-pointer text-sign">The whole task</summary>
                            <p className="mt-2 max-w-3xl break-words whitespace-pre-wrap text-muted">{details}</p>
                        </details>
                    )}
                    {run.ticket_source && (
                        <p className="mt-1 text-sm text-muted">
                            From{' '}
                            <a
                                href={run.ticket_source.url}
                                className="text-sign hover:underline"
                                target="_blank"
                                rel="noreferrer"
                            >
                                {run.ticket_source.reference}
                            </a>
                            {run.ticket_source.author && <> · opened by {run.ticket_source.author}</>}
                            {run.improvement && (
                                <>
                                    {' '}
                                    · proposed by Tollgate, so it may change only the paths the rules give{' '}
                                    {kindPaths[run.improvement]}
                                </>
                            )}
                        </p>
                    )}
                </div>
                <div className="flex shrink-0 flex-wrap items-center gap-1.5 sm:flex-col sm:items-end">
                    <div className="flex items-center gap-2">
                        <Badge value={run.status} />
                        {canStop && !ownComputer && !stopping && (
                            <button
                                type="button"
                                onClick={() => setStopping(true)}
                                className="flex items-center gap-1.5 rounded-lg border border-rule bg-white px-3 py-1.5 text-sm font-medium text-stop hover:bg-paper"
                            >
                                <Icon name="stop" className="size-4" />
                                Stop
                            </button>
                        )}
                    </div>
                    {run.challenger && challengerRan(run.challenger) && (
                        <span className="flex items-center gap-1 rounded-full bg-live/20 px-2.5 py-0.5 text-xs font-medium">
                            <Icon name="analyze" className="size-3" />
                            Challenger
                        </span>
                    )}
                </div>
            </div>

            {canStop && !ownComputer && stopping && (
                <div className="mb-6 rounded-xl border border-stop/40 bg-white p-4 text-sm shadow-sm">
                    <p className="font-medium">
                        {part ? (part.tested ? 'Stop the whole run?' : 'Stop the whole team?') : 'Stop this run?'}
                    </p>
                    <StopForm
                        runId={run.id}
                        says={
                            team || part
                                ? 'Every agent on it ends now, and what they have done is thrown away. Nothing is delivered.'
                                : 'Its agent ends now, and what it has done is thrown away. Nothing is delivered.'
                        }
                        stop={part && !part.tested ? 'Stop the team' : 'Stop the run'}
                        keep="Let it go on"
                        onKeep={() => setStopping(false)}
                    />
                </div>
            )}

            {part && <PartNote part={part} />}

            {run.challenger && <ChallengerNote draw={run.challenger} />}

            <RunMap
                key={run.id}
                told={{
                    run,
                    project,
                    steps,
                    events,
                    gateway,
                    loopRules,
                    week,
                    ownComputer: ownComputer && {
                        yours: ownComputer.command !== null,
                        opened: ownComputer.opened_at !== null,
                    },
                    requester: { name: requester.name, you: requester.id === auth.user?.id },
                    approvers: approvals
                        .filter((approval) => approval.candidate_hash === run.candidate_hash)
                        .flatMap((approval) =>
                            approval.approver
                                ? [approval.approver.id === auth.user?.id ? 'you' : approval.approver.name]
                                : [],
                        ),
                    mayDecide,
                    canApprove,
                    approvedByYou,
                    approvals: approvalsOf(run, stillNeeded, approvals.length),
                    declinedFor: declined?.reason ?? null,
                    team: team && asDrafted(team, changedPlan),
                    part,
                    next: next ? { id: next.id, number: next.number } : null,
                    mostCalls: MOST_CALLS,
                    checksSecurity: security !== null && security.wanted && security.check === null,
                    home,
                    checking,
                    security,
                    guide: changeGuide,
                    proof,
                    lessons,
                    usedBy,
                }}
                patch={patch}
                attempts={attempts}
                live={live}
                heading={whereItIs(run, steps)}
                items={steps.map((step) => {
                    // Sending back ends this attempt without failing it: the change goes on.
                    const sentBack = step.state === 'failed' && run.status === 'sent_back';
                    return {
                        label:
                            step.state === 'failed' && step.key === 'merged'
                                ? 'Closed'
                                : step.state === 'failed' && run.status === 'declined'
                                  ? 'Declined'
                                  : sentBack
                                    ? 'Sent back'
                                    : step.label,
                        detail: checking && step.key === 'verified' ? left(checking) : stepDetail(run, step),
                        state: sentBack ? 'done' : step.state,
                        icon: sentBack ? 'reverted' : undefined,
                        warn: sentBack,
                    };
                })}
            />

            {team && <TeamCard run={run} team={team} draft={changedPlan} onDraft={setDraft} />}

            {checking ? (
                <ChecksUnderWay checking={checking} terminal={handedOverHere} lidOpen={lidOpen} battery={battery} />
            ) : (
                lidOpen && (
                    <ul className="mb-6 space-y-2 rounded-xl border border-rule bg-white px-4 py-3 text-sm shadow-sm sm:px-5">
                        {battery !== null && <OnBattery percent={battery} what="the run stops" />}
                        <LidOpen what="the run stands" />
                    </ul>
                )
            )}

            {live && beforeAndAfter && <div className="mb-6">{beforeAndAfter}</div>}

            {ownComputer && (
                <OnTheirComputer
                    standing={ownComputer}
                    runId={run.id}
                    requester={requester.name}
                    byItself={run.by_itself}
                    task={run.ticket}
                    canStop={canStop}
                    team={team}
                />
            )}

            {(attempts.list.length > 1 || attempts.not_retried) && <Attempts attempts={attempts} current={run.id} />}

            {next && (
                <div className="mb-6 flex flex-wrap items-start gap-3 rounded-xl border border-amber/60 bg-amber/10 px-4 py-3 text-sm">
                    <span className="flex size-8 shrink-0 items-center justify-center rounded-full bg-amber text-ink">
                        <Icon name="reverted" className="size-4" />
                    </span>
                    <div className="min-w-0 flex-1">
                        <p className="font-medium">
                            {next.by_itself === 'failed_checks' ? (
                                <>Its checks failed, so Tollgate tried again by itself</>
                            ) : next.by_itself === 'answered_request' ? (
                                <>Its pull request was answered, so Tollgate tried again by itself</>
                            ) : (
                                <>Sent back{next.by && <> by {next.by}</>}</>
                            )}
                            {next.at && <> · {new Date(next.at).toLocaleString()}</>}
                        </p>
                        {next.by_itself === 'failed_checks' ? (
                            <p className="mt-0.5">
                                {run.tests_first
                                    ? 'The tests stay as they are. An agent works on the code again, and was told what failed.'
                                    : team
                                      ? 'One agent goes on from what the team made. It was told what failed.'
                                      : 'The next attempt was told what failed, and starts from the same source.'}
                                {run.agent === OWN_COMPUTER && ' It waits for whoever started this one to open it.'}
                            </p>
                        ) : next.by_itself === 'answered_request' ? (
                            <p className="mt-0.5">
                                The next attempt was told how. Once approved, it goes to the same pull request.
                                {run.agent === OWN_COMPUTER && ' It waits for whoever started this one to open it.'}
                            </p>
                        ) : (
                            next.notes && <p className="mt-0.5 whitespace-pre-wrap">{next.notes}</p>
                        )}
                    </div>
                    <Link
                        href={`/runs/${next.id}`}
                        className="flex shrink-0 items-center gap-1.5 self-center rounded-lg bg-sign px-3 py-1.5 font-medium text-white hover:bg-sign-deep"
                    >
                        Attempt {next.number}
                        <Icon name="arrow" className="size-4" />
                    </Link>
                </div>
            )}

            {declined ? (
                <div className="mb-6 flex items-start gap-3 rounded-xl border border-stop/40 bg-stop/10 px-4 py-3 text-sm">
                    <span className="flex size-8 shrink-0 items-center justify-center rounded-full bg-stop text-white">
                        <Icon name="blocked" className="size-4" />
                    </span>
                    <div>
                        <p className="font-medium text-stop">
                            Declined{declined.by && <> by {declined.by}</>}
                            {declined.at && <> · {new Date(declined.at).toLocaleString()}</>}
                        </p>
                        <p className="mt-0.5 whitespace-pre-wrap text-ink">{declined.reason}</p>
                        <p className="mt-1 text-xs text-muted">The run has ended. Nothing was delivered.</p>
                    </div>
                </div>
            ) : run.status === 'stopped' ? (
                <div className="mb-6 flex items-start gap-3 rounded-xl border border-rule bg-white px-4 py-3 text-sm shadow-sm">
                    <span className="flex size-8 shrink-0 items-center justify-center rounded-full bg-rule text-ink">
                        <Icon name="stop" className="size-4" />
                    </span>
                    <div>
                        <p className="font-medium">{run.failure}</p>
                        <p className="mt-0.5 text-muted">Its agent was ended and nothing was delivered.</p>
                    </div>
                </div>
            ) : (
                run.failure && (
                    <p className="mb-6 rounded border border-stop/40 bg-stop/10 px-4 py-3 text-sm text-stop">
                        {run.failure}
                    </p>
                )
            )}

            {home === undefined ? (
                <Looking />
            ) : (
                home && (
                    <WhatIsLeft
                        home={home}
                        owner={requester.name}
                        mine={requester.id === auth.user?.id}
                        terminal={handedOverHere}
                    />
                )
            )}

            {run.delivery && (
                <p className="mb-6 rounded border border-sign/40 bg-sign/10 px-4 py-3 text-sm">
                    Delivered as {run.delivery.ready ? 'a pull request, ready for review' : 'a draft for review'}:{' '}
                    <a
                        href={run.delivery.url}
                        className="font-medium text-sign hover:underline"
                        target="_blank"
                        rel="noreferrer"
                    >
                        {run.delivery.url}
                    </a>{' '}
                    (branch <code className="font-mono">{run.delivery.branch}</code>, commit{' '}
                    <Hash value={run.delivery.commit} length={10} />)
                    {run.outcome?.state === 'closed' && (
                        <> Closed without merging {new Date(run.outcome.at).toLocaleString()}.</>
                    )}
                    {run.outcome?.state === 'updated' && next && (
                        <>
                            {' '}
                            It holds{' '}
                            <Link href={`/runs/${next.id}`} className="font-medium text-sign hover:underline">
                                a later attempt
                            </Link>{' '}
                            since {new Date(run.outcome.at).toLocaleString()}.
                        </>
                    )}
                    {run.outcome?.state === 'merged' && run.outcome.head === run.delivery.commit && (
                        <> Merged as delivered {new Date(run.outcome.at).toLocaleString()}.</>
                    )}
                </p>
            )}

            {run.delivery && run.outcome?.state === 'merged' && run.outcome.head !== run.delivery.commit && (
                <p className="mb-6 rounded border border-stop/40 bg-stop/10 px-4 py-3 text-sm text-stop">
                    Merged {new Date(run.outcome.at).toLocaleString()} with commits no one approved in Tollgate: the
                    request's head was{' '}
                    {run.outcome.head ? <Hash value={run.outcome.head} length={10} /> : 'not reported'}, not the
                    delivered commit.
                </p>
            )}

            {run.delivery && run.outside && (
                <OutsideChecks outside={run.outside} host={hostNames[run.delivery.provider]} />
            )}

            {run.answers && <Answers answers={run.answers} answered={next !== undefined} />}

            {run.audit && <AuditNote audit={run.audit} />}

            {run.ticket_source && run.ticket_source.hidden.length > 0 && (
                <HiddenText items={run.ticket_source.hidden} />
            )}

            {run.agent === OWN_COMPUTER && run.status === 'awaiting_approval' && (
                <div className="mb-6 flex items-start gap-3 rounded-xl border border-amber/60 bg-amber/10 px-4 py-3 text-sm">
                    <Logo service="claude" name="Claude Code" size="size-8" />
                    <p className="min-w-0">
                        <span className="font-medium">
                            {requester.name} ran Claude Code on their own computer, outside Tollgate&apos;s sandbox.
                        </span>{' '}
                        <span className="text-muted">
                            Tollgate rebuilt the change on its own sealed copy, checked its scope and ran the checks in
                            the sandbox.
                        </span>
                    </p>
                </div>
            )}

            <ChangeSet changes={changeSet} run={run.id} mayLetGo={mayLetGo} />

            {patch && (
                <Changes
                    key={run.patch_hash}
                    patch={patch}
                    files={files}
                    hash={run.patch_hash}
                    guide={changeGuide}
                    before={before}
                    notes={notes}
                    place={place}
                />
            )}

            <UsedBy
                projects={usedBy}
                affects={changeGuide?.guide?.affects ?? null}
                run={run.id}
                ready={['awaiting_approval', 'approved', 'delivered'].includes(run.status)}
            />

            <SecurityOnRun
                security={security}
                goTo={goTo}
                ready={patch !== null}
                over={!live && run.status !== 'awaiting_approval'}
            />

            {run.status === 'awaiting_approval' && code ? (
                <ApprovalPanel
                    security={security}
                    runId={run.id}
                    code={code}
                    canApprove={canApprove}
                    canDecline={canDecline}
                    canSendBack={canSendBack}
                    attemptsLeft={attempts.max - run.attempt}
                    approvedByYou={approvedByYou}
                    team={run.team || run.carries_on}
                    tested={run.tests_first}
                    tests={team?.tests && <TestsProof tests={team.tests} report={run.report} />}
                    proof={beforeAndAfter}
                    stillNeeded={stillNeeded}
                    challenger={run.challenger && challengerRan(run.challenger) ? run.challenger : null}
                />
            ) : (
                !live && beforeAndAfter && <Section title="Before and after">{beforeAndAfter}</Section>
            )}

            <LessonsOnRun lessons={lessons} run={run} />

            <dl className="mb-8 grid grid-cols-2 gap-x-8 gap-y-3 rounded-lg border border-rule bg-white p-5 text-sm md:grid-cols-4">
                <Fact label="Mode">{run.mode}</Fact>
                <Fact label="Agent">
                    {agentLogos[run.agent] && (
                        <Logo service={agentLogos[run.agent]} name={run.agent} bare size="mr-1.5 size-4 align-[-3px]" />
                    )}
                    {agentLabels[run.agent] ?? run.agent}
                </Fact>
                <Fact label="Requested by">{requester.name}</Fact>
                <Fact label="Base">
                    {run.base_ref} <Hash value={run.base_commit} length={10} />
                </Fact>
                <Fact label="Sealed tree">
                    <Hash value={run.seal_hash} />
                </Fact>
                <Fact label="Patch">
                    <Hash value={run.patch_hash} />
                </Fact>
                {run.agent === OWN_COMPUTER ? (
                    <Fact label="Cost">{requester.name}&apos;s own Claude plan</Fact>
                ) : run.plan_token_limit === null ? (
                    <Fact label="Cost">
                        ${(run.budget_spent_cents / 100).toFixed(2)} of ${(run.budget_reserved_cents / 100).toFixed(2)}{' '}
                        reserved
                    </Fact>
                ) : (
                    <Fact label="ChatGPT plan">
                        {tokens(planTokens ?? 0)} of {tokens(run.plan_token_limit)} tokens
                    </Fact>
                )}
            </dl>

            <Section title="Rules in force">
                <ul className="rounded-lg border border-rule bg-white text-sm">
                    {rules.map((rule) => (
                        <li
                            key={rule.id}
                            className="flex items-center justify-between border-b border-rule px-4 py-2 last:border-0"
                        >
                            <Link href={`/rule-versions/${rule.id}`} className="text-sign hover:underline">
                                {rule.set} v{rule.number}
                            </Link>
                            <span className="text-muted">
                                {rule.level} · <Hash value={rule.fingerprint} />
                            </span>
                        </li>
                    ))}
                    {rules.length === 0 && <li className="px-4 py-2 text-muted">No rule versions were in force.</li>}
                </ul>
            </Section>

            {run.violations && run.violations.length > 0 && (
                <Section title="Scope violations">
                    <ul className="rounded-lg border border-stop/40 bg-white text-sm text-stop">
                        {run.violations.map((violation) => (
                            <li key={violation} className="border-b border-rule px-4 py-2 last:border-0">
                                {violation}
                            </li>
                        ))}
                    </ul>
                </Section>
            )}

            {run.report && (
                <Section
                    title={part?.tests ? 'The tests alone, without the code' : 'Independent verification'}
                    aside={
                        <span className="text-xs text-muted">
                            {run.report.isolated ? 'isolated' : 'NOT isolated'} {run.report.sandbox} ·{' '}
                            {run.report.image.split('@')[0]}
                        </span>
                    }
                >
                    {part?.tests && (
                        <p className="mb-3 text-sm text-muted">
                            Your checks ran on these tests before there was any code for them. One that fails here and
                            passes on the whole change shows that the tests ask for something new.
                        </p>
                    )}
                    {(run.report.services ?? []).length > 0 && (
                        <div className="mb-3 flex flex-wrap items-center gap-2 rounded-lg border border-rule bg-white px-4 py-3 text-sm">
                            <span className="text-xs text-muted">Ran beside</span>
                            {(run.report.services ?? []).map((service) => {
                                const [repository, digest = ''] = service.image.split('@sha256:');
                                const logo = repository.split('/').pop()?.split(':')[0] ?? '';
                                return (
                                    <span
                                        key={service.name}
                                        title={service.image}
                                        className="inline-flex items-center gap-2 rounded-full border border-rule bg-paper py-1 pr-3 pl-1.5"
                                    >
                                        <Logo
                                            service={logo === 'postgresql' ? 'postgres' : logo}
                                            name={service.name}
                                            size="size-5"
                                            bare
                                        />
                                        <span className="font-medium">{service.name}</span>
                                        <span className="font-mono text-xs text-muted">
                                            {repository}@{digest.slice(0, 12)}
                                        </span>
                                    </span>
                                );
                            })}
                            <span className="text-xs text-muted">
                                on a network of their own, with passwords made for this run, removed after.
                            </span>
                        </div>
                    )}
                    <div className="overflow-x-auto rounded-lg border border-rule bg-white">
                        <table className="w-full text-sm">
                            <tbody>
                                {run.report.checks.map((check) => (
                                    <tr key={check.name} className="border-b border-rule last:border-0">
                                        <td className="px-4 py-2 font-medium">{check.name}</td>
                                        <td className="px-4 py-2 font-mono text-xs">{check.command.join(' ')}</td>
                                        <td className="px-4 py-2 text-muted">{check.exit}</td>
                                        <td className="px-4 py-2 text-muted">
                                            {(check.duration_ms / 1000).toFixed(1)}s
                                        </td>
                                        <td className="px-4 py-2 text-right">
                                            <Badge value={check.passed ? 'passed' : 'failed'} />
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                    {run.report.checks
                        .filter((check) => !check.passed && check.printed)
                        .map((check) => (
                            <details
                                key={check.name}
                                className="mt-3 rounded-lg border border-stop/30 bg-white px-4 py-3 text-sm"
                            >
                                <summary className="cursor-pointer font-medium">
                                    The end of what {check.name} printed
                                </summary>
                                <pre className="mt-2 max-h-80 overflow-auto font-mono text-xs whitespace-pre-wrap">
                                    {check.printed}
                                </pre>
                            </details>
                        ))}
                </Section>
            )}

            {run.routing && (
                <ModelSection run={run} gateway={gateway} requester={requester.name} planTokens={planTokens} />
            )}

            {run.review?.risk && <RiskSection risk={run.review.risk} goTo={goTo} />}

            {run.review && <ReviewSection review={run.review} />}

            {run.ticket_source && run.ticket_source.acceptance_criteria.length > 0 && (
                <Section title="Acceptance criteria from the ticket">
                    <ul className="list-disc rounded-lg border border-rule bg-white py-3 pr-4 pl-8 text-sm">
                        {run.ticket_source.acceptance_criteria.map((item, index) => (
                            <li key={index}>{item}</li>
                        ))}
                    </ul>
                </Section>
            )}

            {study && run.findings && (
                <Section title="Findings">
                    <p className="rounded-lg border border-rule bg-white p-4 text-sm">
                        This run studied how projects are built.{' '}
                        <Link href="/structure" className="text-sign hover:underline">
                            See what it found
                        </Link>
                    </p>
                </Section>
            )}

            {!study && run.findings && (
                <Section title={part ? 'What the agent said' : 'Findings'}>
                    <pre className="overflow-x-auto rounded-lg border border-rule bg-white p-4 font-mono text-xs whitespace-pre-wrap">
                        {run.findings}
                    </pre>
                </Section>
            )}

            {run.evidence && (
                <Section title="Evidence">
                    <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-rule bg-white p-4 text-sm">
                        <p>
                            {run.evidence.signatures.length > 0 ? (
                                <>
                                    An in-toto statement of this change, signed by key{' '}
                                    <Hash value={run.evidence.signatures[0].keyid} length={16} />. Check it with{' '}
                                    <code className="font-mono text-xs">laravel tollgate:verify-evidence {run.id}</code>
                                    .
                                </>
                            ) : (
                                <span className="text-stop">
                                    An in-toto statement of this change, unsigned: no evidence key was configured when
                                    it was delivered.
                                </span>
                            )}
                        </p>
                        <a
                            href={`/runs/${run.id}/evidence`}
                            className="rounded border border-rule px-3 py-1.5 hover:bg-paper"
                        >
                            Download
                        </a>
                    </div>
                </Section>
            )}

            {approvals.length > 0 && (
                <Section title="Approvals">
                    <ul className="rounded-lg border border-rule bg-white text-sm">
                        {approvals.map((approval) => (
                            <li key={approval.id} className="flex justify-between px-4 py-2">
                                <span>{approval.approver?.name ?? 'Unknown'}</span>
                                <Hash value={approval.candidate_hash} />
                            </li>
                        ))}
                    </ul>
                </Section>
            )}

            <Section title="Journal">
                <ol className="rounded-lg border border-rule bg-white font-mono text-xs">
                    {events.map((event) => (
                        <li
                            key={event.id}
                            className="grid grid-cols-[3rem_12rem_1fr_auto] gap-3 border-b border-rule px-4 py-1.5 last:border-0"
                        >
                            <span className="text-muted">{event.seq}</span>
                            <span>{event.kind}</span>
                            <span className="truncate text-muted">{event.payload}</span>
                            <Hash value={event.hash} length={8} />
                        </li>
                    ))}
                </ol>
            </Section>
        </Layout>
    );
}

/** How many approvals the change has of the ones it needs, once it is scored. */
function approvalsOf(run: AgentRun, stillNeeded: NeededApproval[], given: number) {
    const needed = run.review?.risk?.requirements;
    if (!needed) return null;
    if (run.status !== 'awaiting_approval') return { have: given, need: given };
    const missing = Math.max(0, ...stillNeeded.map((one) => one.approvals - (one.have ?? 0)));
    return { have: given, need: given + missing };
}

/** Whether the run is the challenger's: drawn for it and allowed it. */
const challengerRan = (draw: ChallengerDraw) => draw.drawn && draw.refused === null;

/** The challenger's name: its agent, its route, or both. */
function challengerName(draw: ChallengerDraw) {
    const agent = draw.agent ? (agentLabels[draw.agent] ?? draw.agent) : null;
    if (agent && draw.route) return `${agent} on the ${draw.route} route`;
    return agent ?? `the ${draw.route} route`;
}

/** What the run drew: the challenger's run, the usual route, or drawn but not allowed it. */
function ChallengerNote({ draw }: { draw: ChallengerDraw }) {
    const ran = challengerRan(draw);
    const level = draw.level === 'org' ? 'the organization' : draw.level.replace(/^(team|repo):/, '$1 ');
    return (
        <section
            aria-label="Challenger"
            className={`mb-6 flex flex-col gap-3 rounded-xl border p-4 shadow-sm sm:flex-row sm:items-center ${
                ran ? 'border-live bg-live/10' : 'border-rule bg-white'
            }`}
        >
            <div className="flex min-w-0 flex-1 items-start gap-3">
                <span
                    className={`flex size-9 shrink-0 items-center justify-center rounded-lg ${
                        ran ? 'bg-live/30' : draw.refused ? 'bg-amber/25' : 'bg-paper'
                    }`}
                >
                    <Icon name={draw.refused ? 'blocked' : 'analyze'} className="size-5" />
                </span>
                <div className="min-w-0 text-sm">
                    <p className="font-medium">
                        {ran
                            ? `A challenger’s run: ${challengerName(draw)}`
                            : draw.drawn
                              ? `Drawn for ${challengerName(draw)}, but it took the usual route`
                              : 'Drawn for the usual route'}
                    </p>
                    <p className="mt-0.5 text-muted">
                        {draw.refused
                            ? `Why: ${draw.refused}.`
                            : `The rules of ${level} send ${draw.share}% of build runs to ${challengerName(draw)}, so the scorecards can set it beside the usual route. Which changes go is a draw no one picks, and every attempt stays on its side.`}
                    </p>
                </div>
            </div>
            <div className="w-full shrink-0 sm:w-40" aria-hidden="true">
                <div className="flex h-2.5 gap-0.5 overflow-hidden rounded-full bg-paper">
                    <div className="h-full bg-live" style={{ width: `${draw.share}%` }} />
                    {draw.share < 100 && <div className="h-full flex-1 bg-sign" />}
                </div>
                <p className="mt-1 text-xs text-muted tabular-nums">
                    {draw.share}% challenger · {100 - draw.share}% usual
                </p>
            </div>
        </section>
    );
}

function ApprovalPanel({
    security,
    runId,
    code,
    canApprove,
    canDecline,
    canSendBack,
    attemptsLeft,
    approvedByYou,
    team,
    tested,
    tests,
    proof,
    stillNeeded,
    challenger,
}: {
    security: RunSecurity | null;
    runId: number;
    code: string;
    canApprove: boolean;
    canDecline: boolean;
    canSendBack: boolean;
    attemptsLeft: number;
    approvedByYou: boolean;
    /** Whether a team made the change, so the next attempt goes on from it. */
    team: boolean;
    /** Whether another agent wrote the tests. */
    tested: boolean;
    /** What those tests prove. */
    tests: ReactNode;
    /** Whether the bug the task tells of is gone. */
    proof: ReactNode;
    stillNeeded: NeededApproval[];
    challenger: ChallengerDraw | null;
}) {
    const you = usePage<SharedProps>().props.auth.user?.id;
    const delivers = lastIsYours(stillNeeded, you);
    return (
        <section aria-labelledby="approve" className="mb-8 scroll-mt-20 rounded-lg border-2 border-amber bg-white p-5">
            <h2 id="approve" className="scroll-mt-26 text-lg font-semibold lg:scroll-mt-10">
                Approve this exact change
            </h2>
            <p className="mt-1 text-sm text-muted">
                Read the change above and the verification below. Approval binds to this candidate only: any later
                change to the patch, the report or the rules voids it.
            </p>
            {challenger && (
                <p className="mt-2 flex items-start gap-2 rounded-lg bg-live/10 p-2.5 text-sm">
                    <Icon name="analyze" className="mt-0.5 size-4 shrink-0" />
                    <span>
                        This is a challenger’s run, sent to {challengerName(challenger)} by the draw. It went through
                        the same checks, and needs the same approvals as any other.
                    </span>
                </p>
            )}
            {tests && <div className="mt-3">{tests}</div>}
            {proof && <div className="mt-3">{proof}</div>}
            <StillNeeded needed={stillNeeded} you={you} />
            {canApprove ? (
                <Form action={`/runs/${runId}/approval`} method="post" className="mt-4 flex flex-wrap items-end gap-3">
                    {({ errors, processing }) => (
                        <>
                            <Looks security={security} error={errors.looked_at} />
                            <div>
                                <label htmlFor="code" className="mb-1 block text-sm">
                                    Type the confirmation code{' '}
                                    <code className="rounded bg-paper px-1.5 py-0.5 font-mono font-semibold">
                                        {code}
                                    </code>
                                </label>
                                <input
                                    id="code"
                                    name="code"
                                    autoComplete="off"
                                    spellCheck={false}
                                    required
                                    className="w-48 rounded border border-rule px-3 py-2 font-mono"
                                />
                                {errors.code && <p className="mt-1 text-sm text-stop">{errors.code}</p>}
                            </div>
                            <button
                                type="submit"
                                disabled={processing}
                                className="rounded bg-sign px-4 py-2 font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                            >
                                {delivers ? 'Approve and deliver' : 'Approve'}
                            </button>
                        </>
                    )}
                </Form>
            ) : (
                <p className="mt-3 text-sm">
                    {approvedByYou
                        ? 'You approved this change. It waits for the approvals above.'
                        : 'You cannot approve this change.'}
                </p>
            )}
            {canDecline && (
                <NotReady
                    runId={runId}
                    canSendBack={canSendBack}
                    attemptsLeft={attemptsLeft}
                    team={team}
                    tested={tested}
                    open={lookAt(security).open}
                />
            )}
        </section>
    );
}

/**
 * Sending back and declining, behind a second click under the approval form so neither
 * is done by reflex.
 */
function NotReady({
    runId,
    canSendBack,
    attemptsLeft,
    team,
    tested,
    open: openPoints,
}: {
    runId: number;
    canSendBack: boolean;
    attemptsLeft: number;
    team: boolean;
    tested: boolean;
    /** What the security check left open. */
    open: Point[];
}) {
    const drafted = useDraft('send_back');
    const draft = canSendBack && drafted?.fields.run === runId ? drafted.fields : null;
    const [open, setOpen] = useState<'send-back' | 'decline' | null>(draft ? 'send-back' : null);
    /** The notes written from the open points, once someone asked for them. */
    const [written, setWritten] = useState<string | null>(null);
    const toggle = (form: 'send-back' | 'decline') => setOpen(open === form ? null : form);
    const choice = (form: 'send-back' | 'decline', active: string, idle: string) =>
        `flex items-center gap-1.5 rounded-lg border px-3 py-1.5 text-sm font-medium ${open === form ? active : idle}`;
    return (
        <div className="mt-5 border-t border-rule pt-4">
            {draft && <DraftNote next="Read the notes and change what you like, then send it back." />}
            <p className="mb-2 text-sm text-muted">Not ready to approve it?</p>
            <div className="flex flex-wrap gap-2">
                {canSendBack && openPoints.length > 0 && (
                    <button
                        type="button"
                        onClick={() => {
                            setWritten(fixes(openPoints));
                            setOpen('send-back');
                        }}
                        className="flex items-center gap-1.5 rounded-lg border border-sign px-3 py-1.5 text-sm font-medium text-sign hover:bg-tint"
                    >
                        <Icon name="guard" className="size-4" />
                        Have the agent fix {openPoints.length === 1 ? 'the open point' : 'the open points'}
                    </button>
                )}
                {canSendBack ? (
                    <button
                        type="button"
                        aria-expanded={open === 'send-back'}
                        onClick={() => toggle('send-back')}
                        className={choice(
                            'send-back',
                            'border-amber bg-amber/20 text-ink',
                            'border-rule text-ink hover:border-amber',
                        )}
                    >
                        <Icon name="reverted" className="size-4" />
                        Send back with notes
                    </button>
                ) : (
                    <span className="flex items-center gap-1.5 rounded-lg border border-dashed border-rule px-3 py-1.5 text-sm text-muted">
                        <Icon name="reverted" className="size-4" />
                        No attempts left to send it back
                    </span>
                )}
                <button
                    type="button"
                    aria-expanded={open === 'decline'}
                    onClick={() => toggle('decline')}
                    className={choice(
                        'decline',
                        'border-stop bg-stop/10 text-stop',
                        'border-rule text-stop hover:border-stop',
                    )}
                >
                    <Icon name="blocked" className="size-4" />
                    Decline this change
                </button>
            </div>
            {open === 'send-back' && (
                <Form action={`/runs/${runId}/send-back`} method="post" onSuccess={draftSent} className="mt-4 max-w-xl">
                    {({ errors, processing }) => (
                        <>
                            <label htmlFor="notes" className="mb-1 block text-sm font-medium">
                                {tested
                                    ? 'What should change, in the tests or the code?'
                                    : 'What should the agent change?'}
                            </label>
                            <p className="mb-2 text-xs text-muted">
                                {tested
                                    ? 'The test writer reads your notes first and changes the tests if they call for it. Then an agent goes on with the code.'
                                    : team
                                      ? 'One agent goes on from the change as it is, with your notes.'
                                      : 'The agent tries again from the same source with your notes and its last change.'}{' '}
                                The new attempt is checked and verified again and needs its own approvals.{' '}
                                {attemptsLeft === 1
                                    ? 'This is the last attempt the rules allow.'
                                    : `The rules allow ${attemptsLeft} more attempts.`}
                            </p>
                            <textarea
                                key={written ? 'written' : 'own'}
                                id="notes"
                                name="notes"
                                defaultValue={written ?? draft?.notes}
                                rows={written || draft ? 8 : 4}
                                maxLength={4000}
                                required
                                className="w-full rounded-lg border border-rule p-3 text-sm"
                            />
                            {errors.notes && <p className="mt-1 text-sm text-stop">{errors.notes}</p>}
                            <button
                                type="submit"
                                disabled={processing}
                                className="mt-2 flex items-center gap-1.5 rounded-lg bg-amber px-4 py-2 text-sm font-medium text-ink hover:brightness-95 disabled:opacity-60"
                            >
                                <Icon name="reverted" className="size-4" />
                                Send back
                            </button>
                        </>
                    )}
                </Form>
            )}
            {open === 'decline' && (
                <Form action={`/runs/${runId}/decline`} method="post" className="mt-4 max-w-xl">
                    {({ errors, processing }) => (
                        <>
                            <label htmlFor="reason" className="mb-1 block text-sm font-medium">
                                Why are you declining it?
                            </label>
                            <p className="mb-2 text-xs text-muted">
                                The run ends and nothing is delivered. The reason is kept in the run&apos;s journal.
                            </p>
                            <textarea
                                id="reason"
                                name="reason"
                                rows={3}
                                maxLength={2000}
                                required
                                className="w-full rounded-lg border border-rule p-3 text-sm"
                            />
                            {errors.reason && <p className="mt-1 text-sm text-stop">{errors.reason}</p>}
                            <button
                                type="submit"
                                disabled={processing}
                                className="mt-2 flex items-center gap-1.5 rounded-lg border border-stop px-4 py-2 text-sm font-medium text-stop hover:bg-stop hover:text-white disabled:opacity-60"
                            >
                                <Icon name="blocked" className="size-4" />
                                Decline
                            </button>
                        </>
                    )}
                </Form>
            )}
        </div>
    );
}

/** How an attempt ended, or where it is, as an icon and a few words. */
function attemptState(status: AgentRun['status']): { icon: IconName; label: string; tone: string } {
    switch (status) {
        case 'sent_back':
            return { icon: 'reverted', label: 'Sent back', tone: 'bg-amber text-ink' };
        case 'awaiting_plan':
            return { icon: 'waiting', label: 'Its plan waits', tone: 'bg-amber/30 text-ink' };
        case 'awaiting_approval':
            return { icon: 'waiting', label: 'Waiting for approval', tone: 'bg-amber/30 text-ink' };
        case 'delivered':
        case 'completed':
            return {
                icon: 'check',
                label: status === 'delivered' ? 'Delivered' : 'Finished',
                tone: 'bg-sign text-white',
            };
        case 'declined':
            return { icon: 'blocked', label: 'Declined', tone: 'bg-stop text-white' };
        case 'rejected':
        case 'failed':
        case 'blocked':
        case 'stopped':
            return { icon: 'stop', label: 'Stopped', tone: 'bg-stop/15 text-stop' };
        default:
            return { icon: 'progress', label: 'In progress', tone: 'bg-live/30 text-ink' };
    }
}

/** Says what stopping a run does, and stops it. */
function StopForm({
    runId,
    says,
    stop,
    keep,
    onKeep,
}: {
    runId: number;
    says: string;
    stop: string;
    keep: string;
    onKeep: () => void;
}) {
    return (
        <Form action={`/runs/${runId}/stop`} method="post">
            {({ processing }) => (
                <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
                    <span className="min-w-0 flex-1 basis-60 text-muted">{says}</span>
                    <button
                        type="submit"
                        disabled={processing}
                        className="rounded-lg bg-stop px-3 py-1.5 font-medium text-white hover:brightness-95 disabled:opacity-60"
                    >
                        {stop}
                    </button>
                    <button
                        type="button"
                        onClick={onKeep}
                        className="rounded-lg border border-rule bg-white px-3 py-1.5 hover:bg-paper"
                    >
                        {keep}
                    </button>
                </div>
            )}
        </Form>
    );
}

/** The steps of a team on a person's own computer, as their terminal goes through them. */
function teamSteps(team: Team): StepperItem[] {
    const parts = team.plan?.parts ?? [];
    const done = parts.filter((part) => isDone(part.state)).length;
    const planned = team.plan !== null || team.failure !== null;
    const started = team.started_at !== null;
    return [
        {
            label: 'Claude Code plans',
            detail: planned ? 'Planned' : 'In a terminal on this computer',
            state: planned ? 'done' : 'current',
        },
        {
            label: 'You start the plan',
            detail: started ? 'Started' : 'In the terminal, or here',
            state: started ? 'done' : planned ? 'current' : 'waiting',
        },
        {
            label: 'The agents work',
            detail: started ? `${done} of ${parts.length} done` : 'At the same time where they can',
            state: started ? 'current' : 'waiting',
        },
        { label: 'One change', detail: 'Tollgate joins and checks it', state: 'waiting' },
    ];
}

/** The same for a test writer and whoever writes the code. */
function pairSteps(team: Team, opened: boolean): StepperItem[] {
    const parts = team.plan?.parts ?? [];
    const tests = parts.find((part) => part.tests);
    const written = tests !== undefined && isDone(tests.state);
    const coding = coders(parts)[0]?.state === 'working' && opened;
    return [
        {
            label: 'The tests get written',
            detail: written
                ? tests.state === 'kept'
                    ? 'Kept from last time'
                    : 'Written, and locked'
                : opened
                  ? 'Claude Code works by itself'
                  : 'Start it in a terminal on this computer',
            state: written ? 'done' : 'current',
        },
        {
            label: 'Work in Claude Code',
            detail: coding ? 'Leave with /exit when it is done' : 'It opens for the code',
            state: written ? 'current' : 'waiting',
        },
        { label: 'One change', detail: 'Tollgate joins and checks it', state: 'waiting' },
    ];
}

/** The run waits for whoever started it: the command that opens Claude Code, and how to stop. */
function OnTheirComputer({
    standing,
    runId,
    requester,
    byItself,
    task,
    canStop,
    team,
}: {
    standing: OwnComputer;
    runId: number;
    requester: string;
    byItself: AgentRun['by_itself'];
    task: string;
    canStop: boolean;
    team: Team | null;
}) {
    const [asking, setAsking] = useState(false);
    const yours = standing.command !== null;
    const opened = standing.opened_at !== null;
    const until = new Date(standing.waits_until).toLocaleDateString(undefined, { dateStyle: 'medium' });
    return (
        <section
            aria-labelledby="own-computer"
            className="mb-6 rounded-xl border border-sign/40 bg-white shadow-sm ring-4 ring-sign/5"
        >
            <header className="flex flex-wrap items-center gap-x-4 gap-y-2 border-b border-rule p-5">
                <Logo service="claude" name="Claude Code" size="size-11" />
                <div className="min-w-44 flex-1">
                    <h2 id="own-computer" className="text-lg font-semibold">
                        {yours
                            ? team?.led
                                ? 'Your turn: run your team'
                                : opened
                                  ? 'Claude Code is open on your computer'
                                  : 'Your turn: open Claude Code'
                            : `Waiting for ${requester}`}
                    </h2>
                    <p className="text-sm text-muted">
                        {yours
                            ? 'It runs signed in as you, on your own Claude plan.'
                            : 'They run Claude Code on their own computer and hand the change over.'}
                    </p>
                </div>
                <span className="flex items-center gap-1.5 rounded-full bg-tint px-3 py-1 text-xs font-medium text-sign">
                    <Icon name="clock" className="size-3.5" />
                    Waits until {until}
                </span>
            </header>
            <div className="p-5">
                <Stepper
                    items={
                        team
                            ? team.led
                                ? teamSteps(team)
                                : pairSteps(team, opened)
                            : [
                                  {
                                      label: 'Open it',
                                      detail: opened ? 'Opened' : 'In a terminal on this computer',
                                      state: opened ? 'done' : 'current',
                                  },
                                  {
                                      label: 'Work in Claude Code',
                                      detail: 'Leave with /exit when it is done',
                                      state: opened ? 'current' : 'waiting',
                                  },
                                  { label: 'Hand it over', detail: 'Tollgate checks the change', state: 'waiting' },
                              ]
                    }
                />
                {yours && !opened && byItself === 'failed_checks' && (
                    <p className="mt-5 flex items-start gap-2 rounded-lg bg-amber/20 p-3 text-sm">
                        <Icon name="retry" className="mt-0.5 size-4 shrink-0" />
                        The last attempt failed its checks, so Tollgate prepared this one. Claude Code is told what
                        failed.
                    </p>
                )}
                {yours && !opened && byItself === 'answered_request' && (
                    <p className="mt-5 flex items-start gap-2 rounded-lg bg-amber/20 p-3 text-sm">
                        <Icon name="branch" className="mt-0.5 size-4 shrink-0" />
                        The change&apos;s pull request was answered, so Tollgate prepared this attempt. Claude Code is
                        told which checks failed and what your team wrote.
                    </p>
                )}
                {yours && !opened && byItself === 'marked_ticket' && (
                    <div className="mt-5 rounded-lg bg-amber/20 p-3 text-sm">
                        <p className="flex items-start gap-2 font-medium">
                            <Icon name="ticket" className="mt-0.5 size-4 shrink-0" />
                            A marked ticket became this run. Read it before you open Claude Code:
                        </p>
                        <p className="mt-2 max-h-60 overflow-y-auto rounded-md bg-white p-3 break-words whitespace-pre-wrap">
                            {task}
                        </p>
                    </div>
                )}
                {yours && (
                    <div className="mt-5">
                        <CommandBox command={standing.command ?? ''} />
                        <p className="mt-2 text-xs text-muted">
                            {team && !team.led
                                ? 'First Claude Code writes the tests by itself, where it can read and edit files in its own copy and can run nothing. Then it opens for you, and you write the code with it. It asks whether you trust the folder, which is a copy of your project outside Tollgate’s sandbox, so read what it asks to do before you allow it.'
                                : team
                                  ? 'One command does it all: it plans, shows you the plan, and runs the agents at the same time. The agents can read and edit files in their own copy, and can run nothing. Stopped halfway? The same command goes on where it was.'
                                  : opened
                                    ? 'Closed the terminal? Your work is kept. The same command hands it over, or goes on where you were.'
                                    : 'Claude Code first asks whether you trust the folder, which is a copy of your project. It runs outside Tollgate’s sandbox, so read what it asks to do before you allow it.'}
                        </p>
                    </div>
                )}
                {canStop && (
                    <div className="mt-4 text-sm">
                        {asking ? (
                            <StopForm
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
                )}
            </div>
        </section>
    );
}

/** What the pull request was answered with: its failed checks and the comments on its code. */
function Answers({ answers, answered }: { answers: RequestAnswers; answered: boolean }) {
    const { failed, comments, running, waiting, unread } = answers;
    return (
        <section aria-label="On the pull request" className="mb-6 rounded-xl border border-rule bg-white p-5 shadow-sm">
            <div className="flex flex-wrap items-center justify-between gap-3">
                <h2 className="flex items-center gap-2 text-sm font-medium">
                    <Icon name="branch" className="size-4" />
                    On the pull request
                </h2>
                <span className="flex flex-wrap gap-1.5 text-xs font-semibold">
                    {running && <span className="rounded-full bg-live/20 px-2.5 py-0.5">Checks running</span>}
                    {failed.length > 0 && (
                        <span className="rounded-full bg-stop px-2.5 py-0.5 text-white">
                            {failed.length} failed {failed.length === 1 ? 'check' : 'checks'}
                        </span>
                    )}
                    {comments.length > 0 && (
                        <span className="rounded-full bg-amber px-2.5 py-0.5 text-ink">
                            {comments.length} {comments.length === 1 ? 'comment' : 'comments'}
                        </span>
                    )}
                </span>
            </div>
            {failed.length > 0 && (
                <ul className="mt-3 flex flex-wrap gap-2">
                    {failed.map((check, index) => (
                        <li
                            key={index}
                            className="flex items-center gap-1.5 rounded-lg border border-stop/40 bg-stop/5 px-3 py-1.5 text-sm"
                        >
                            <Icon name="stop" className="size-3.5 text-stop" />
                            {check.url ? (
                                <a href={check.url} target="_blank" rel="noreferrer" className="hover:underline">
                                    {check.name}
                                </a>
                            ) : (
                                check.name
                            )}
                        </li>
                    ))}
                </ul>
            )}
            {comments.length > 0 && (
                <ul className="mt-3 space-y-2">
                    {comments.map((comment) => (
                        <li key={comment.id} className="rounded-lg border border-rule px-3 py-2 text-sm">
                            <p className="flex flex-wrap items-center gap-x-2 text-xs text-muted">
                                <span className="font-medium text-ink">{comment.by || 'Someone'}</span>
                                {comment.place && <code className="font-mono break-all">{comment.place}</code>}
                                {comment.url && (
                                    <a
                                        href={comment.url}
                                        target="_blank"
                                        rel="noreferrer"
                                        className="text-sign hover:underline"
                                    >
                                        Read it there
                                    </a>
                                )}
                            </p>
                            {comment.text !== null ? (
                                <p className="mt-1 max-h-40 overflow-y-auto break-words whitespace-pre-wrap">
                                    {comment.text}
                                </p>
                            ) : (
                                <p className="mt-1 flex items-start gap-1.5 text-muted">
                                    <Icon name="lock" className="mt-0.5 size-3.5 shrink-0" />
                                    The agent isn&apos;t told this one. {comment.held}
                                </p>
                            )}
                        </li>
                    ))}
                </ul>
            )}
            {unread && (
                <p className="mt-3 flex items-start gap-2 rounded-lg bg-amber/20 p-3 text-sm">
                    <Icon name="warning" className="mt-0.5 size-4 shrink-0" />
                    {unread}
                </p>
            )}
            {!answered && waiting && <p className="mt-3 text-sm text-muted">No new attempt so far. {waiting}</p>}
        </section>
    );
}

/** Every attempt at the change as a row of cards, with the attempts the rules still allow. */
function Attempts({ attempts, current }: { attempts: Props['attempts']; current: number }) {
    const left = Math.max(attempts.max - attempts.list.length, 0);
    return (
        <section aria-label="Attempts" className="mb-6 rounded-xl border border-rule bg-white p-5 shadow-sm">
            <div className="mb-3 flex items-baseline justify-between gap-4">
                <h2 className="text-sm font-medium">Attempts</h2>
                <p className="text-xs text-muted">
                    {attempts.list.length} of {attempts.max} the rules allow
                </p>
            </div>
            <ol className="flex flex-wrap items-stretch gap-2">
                {attempts.list.map((attempt, index) => {
                    const state = attemptState(attempt.status);
                    const here = attempt.id === current;
                    return (
                        <li key={attempt.id} className="flex items-center gap-2">
                            {index > 0 && <span aria-hidden className="h-px w-4 bg-rule" />}
                            <Link
                                href={`/runs/${attempt.id}`}
                                aria-current={here ? 'page' : undefined}
                                className={`flex items-center gap-2.5 rounded-lg border px-3 py-2 text-sm ${
                                    here ? 'border-sign ring-2 ring-sign/30' : 'border-rule hover:border-sign/60'
                                }`}
                            >
                                <span
                                    className={`flex size-7 shrink-0 items-center justify-center rounded-full ${state.tone}`}
                                >
                                    <Icon name={state.icon} className="size-3.5" />
                                </span>
                                <span>
                                    <span className="block font-medium">Attempt {attempt.number}</span>
                                    <span className="block text-xs text-muted">
                                        {state.label} · run #{attempt.id}
                                    </span>
                                    {attempt.by_itself === 'failed_checks' && (
                                        <span className="mt-0.5 flex items-center gap-1 text-xs font-medium text-sign">
                                            <Icon name="retry" className="size-3" />
                                            Tried again by itself
                                        </span>
                                    )}
                                    {attempt.by_itself === 'answered_request' && (
                                        <span className="mt-0.5 flex items-center gap-1 text-xs font-medium text-sign">
                                            <Icon name="branch" className="size-3" />
                                            Pull request answered
                                        </span>
                                    )}
                                </span>
                            </Link>
                        </li>
                    );
                })}
                {Array.from({ length: left }, (_, index) => (
                    <li key={`left-${index}`} className="flex items-center gap-2">
                        <span aria-hidden className="h-px w-4 bg-rule" />
                        <span className="flex items-center gap-2.5 rounded-lg border border-dashed border-rule px-3 py-2 text-sm text-muted">
                            <span className="flex size-7 items-center justify-center rounded-full border border-dashed border-rule">
                                {attempts.list.length + index + 1}
                            </span>
                            Still allowed
                        </span>
                    </li>
                ))}
            </ol>
            {attempts.list
                .filter((attempt) => attempt.id === current && attempt.notes)
                .map((attempt) => (
                    <blockquote
                        key={attempt.id}
                        className="mt-4 rounded-lg border-l-4 border-amber bg-amber/10 px-4 py-3 text-sm"
                    >
                        <p className="mb-1 text-xs font-medium text-muted">
                            This attempt answers the notes{attempt.by && <> from {attempt.by}</>}:
                        </p>
                        <p className="whitespace-pre-wrap">{attempt.notes}</p>
                    </blockquote>
                ))}
            {attempts.not_retried && (
                <p className="mt-4 flex items-start gap-2 rounded-lg bg-paper p-3 text-sm">
                    <Icon name="stop" className="mt-0.5 size-4 shrink-0 text-muted" />
                    <span>
                        <span className="font-medium">Not tried again by itself. </span>
                        {attempts.not_retried}
                    </span>
                </p>
            )}
            {attempts.list
                .filter((attempt) => attempt.id === current && attempt.failed_checks)
                .map((attempt) => (
                    <details
                        key={attempt.id}
                        className="mt-4 rounded-lg border border-rule bg-paper/60 px-4 py-3 text-sm"
                    >
                        <summary className="cursor-pointer font-medium">
                            What the agent was told about the checks that failed
                        </summary>
                        <pre className="mt-2 max-h-80 overflow-auto font-mono text-xs whitespace-pre-wrap">
                            {attempt.failed_checks}
                        </pre>
                    </details>
                ))}
        </section>
    );
}

function Fact({ label, children }: { label: string; children: ReactNode }) {
    return (
        <div>
            <dt className="text-xs text-muted">{label}</dt>
            <dd className="mt-0.5">{children}</dd>
        </div>
    );
}

const tierStyles: Record<Risk['tier'], string> = {
    low: 'bg-sign/10 text-sign-deep',
    medium: 'bg-amber/20 text-ink',
    high: 'bg-stop/10 text-stop',
};

function ReviewerVerdicts({ reviews, goTo }: { reviews: Verdict[]; goTo: GoTo }) {
    return (
        <>
            <p className="mt-4 border-t border-rule pt-3 font-medium">What the reviewers found</p>
            <p className="text-xs text-muted">
                AI reviewers can only add points and approvals. They never approve or lower anything.
            </p>
            <ul className="mt-2 space-y-3">
                {reviews.map((verdict) => (
                    <li key={verdict.reviewer}>
                        <p>
                            <span className="font-medium">{verdict.reviewer}</span>{' '}
                            {verdict.failure ? (
                                <span className="text-stop">gave no verdict: {verdict.failure}.</span>
                            ) : verdict.findings.length === 0 ? (
                                <span className="text-muted">found nothing.</span>
                            ) : (
                                <span className="text-muted">
                                    found {verdict.findings.length} problem{verdict.findings.length === 1 ? '' : 's'}:
                                </span>
                            )}
                        </p>
                        {verdict.findings.length > 0 && (
                            <ul className="mt-1 space-y-1">
                                {verdict.findings.map((finding, index) => (
                                    <li key={index} className="flex gap-3">
                                        <SeverityBadge severity={finding.severity} />
                                        <span className="min-w-0 [overflow-wrap:anywhere] whitespace-pre-line">
                                            <Text text={finding.message} />
                                            {finding.path && (
                                                <PlaceOf
                                                    place={{ path: finding.path, line: finding.line }}
                                                    goTo={goTo}
                                                />
                                            )}
                                        </span>
                                    </li>
                                ))}
                            </ul>
                        )}
                    </li>
                ))}
            </ul>
        </>
    );
}

/** Where a finding is, as a way there when the change has that file. */
function PlaceOf({ place, goTo }: { place: GuidePlace; goTo: GoTo }) {
    const go = goTo(place);
    const text = <Text text={`${place.path}${place.line ? `:${place.line}` : ''}`} />;
    if (!go) return <span className="ml-1 font-mono text-xs text-muted">{text}</span>;
    return (
        <button type="button" onClick={go} className="ml-1 text-left font-mono text-xs text-sign hover:underline">
            {text}
        </button>
    );
}

function RiskSection({ risk, goTo }: { risk: Risk; goTo: GoTo }) {
    return (
        <Section
            id="risk"
            title="Risk and required approvals"
            aside={<span className="font-mono text-xs text-muted">{risk.model}</span>}
        >
            <div className="rounded-lg border border-rule bg-white p-4 text-sm">
                <p className="flex flex-wrap items-baseline gap-2">
                    <span className="text-2xl font-semibold">{risk.score}</span>
                    <span className={`rounded px-2 py-0.5 text-xs font-medium ${tierStyles[risk.tier]}`}>
                        {risk.tier} risk
                    </span>
                    <span className="text-muted">Every point comes from one of these:</span>
                </p>
                <ul className="mt-3 space-y-1">
                    {risk.factors.map((factor, index) => (
                        <li key={`${factor.name}-${index}`} className="flex gap-3">
                            <span className="w-8 shrink-0 text-right font-mono">+{factor.points}</span>
                            <span>
                                {factor.reason}
                                {factor.paths.length > 0 && (
                                    <span className="ml-1 font-mono text-xs text-muted">{factor.paths.join(', ')}</span>
                                )}
                            </span>
                        </li>
                    ))}
                </ul>
                {risk.reviews && risk.reviews.length > 0 && <ReviewerVerdicts reviews={risk.reviews} goTo={goTo} />}
                <p className="mt-4 border-t border-rule pt-3 font-medium">Approvals the rules require</p>
                <ul className="mt-1 space-y-1">
                    {risk.requirements.map((requirement, index) => (
                        <li key={index}>
                            {requirement.approvals} approval{requirement.approvals === 1 ? '' : 's'}
                            {requirement.role && <> from {aRole(requirement.role as Role)}</>}, for {requirement.reason}{' '}
                            <span className="text-muted">({requirement.level} rules)</span>
                        </li>
                    ))}
                </ul>
            </div>
        </Section>
    );
}

function ReviewSection({ review }: { review: Review }) {
    const rules = review.branch_rules;
    return (
        <Section title="Who else must review">
            <div className="rounded-lg border border-rule bg-white p-4 text-sm">
                {review.codeowners ? (
                    <>
                        <p className="mb-2 text-muted">
                            From <code className="font-mono">{review.codeowners}</code> at the base commit.
                        </p>
                        <ul className="space-y-1">
                            {review.owners.map((owned) => (
                                <li key={owned.path} className="flex flex-wrap justify-between gap-2">
                                    <code className="font-mono text-xs">{owned.path}</code>
                                    <span>
                                        {owned.owners.length > 0 ? (
                                            owned.owners.join(', ')
                                        ) : (
                                            <span className="text-muted">no owner</span>
                                        )}
                                        {owned.optional && <span className="ml-1 text-muted">(optional)</span>}
                                    </span>
                                </li>
                            ))}
                        </ul>
                        {review.problems.length > 0 && (
                            <p className="mt-2 text-stop">Problems in the file: {review.problems.join('; ')}</p>
                        )}
                    </>
                ) : (
                    <p className="text-muted">No CODEOWNERS file at the base commit.</p>
                )}
                {rules && (
                    <p className="mt-3 border-t border-rule pt-3">
                        {rules.readable ? (
                            <>
                                <code className="font-mono">{rules.branch}</code> requires{' '}
                                {rules.required_approvals ?? 0} approving review
                                {rules.required_approvals === 1 ? '' : 's'}
                                {rules.code_owner_review && ', a code owner review'}
                                {rules.required_checks.length > 0 && (
                                    <> and the checks {rules.required_checks.join(', ')}</>
                                )}
                                .{rules.note && <span className="text-muted"> {rules.note}.</span>}
                            </>
                        ) : (
                            <span className="text-muted">
                                Could not read the rules for <code className="font-mono">{rules.branch}</code>
                                {rules.note && <>: {rules.note}</>}. The code host still enforces them.
                            </span>
                        )}
                    </p>
                )}
            </div>
        </Section>
    );
}

const fileFates = { kept: 'kept', changed: 'changed again', undone: 'undone' } as const;

function AuditNote({ audit }: { audit: Audit }) {
    const notKept = audit.files.filter((file) => file.fate !== 'kept');
    const when = `${audit.days_after_merge} days after the merge`;
    return (
        <div
            className={`mb-6 rounded border px-4 py-3 text-sm ${audit.fate === 'kept' ? 'border-rule bg-white' : 'border-amber/60 bg-amber/10'}`}
        >
            {audit.fate === 'kept' && (
                <p>
                    Still on <code className="font-mono">{audit.branch}</code> as approved, {when}.
                </p>
            )}
            {audit.fate === 'reverted' && (
                <p>
                    Reverted: every file was back as it was on <code className="font-mono">{audit.branch}</code>, {when}
                    .
                </p>
            )}
            {audit.fate === 'reworked' && (
                <p>
                    Reworked on <code className="font-mono">{audit.branch}</code> within {audit.days_after_merge} days
                    of the merge:
                </p>
            )}
            {audit.fate === 'reworked' && (
                <ul className="mt-1 list-disc pl-5 font-mono text-xs">
                    {notKept.map((file) => (
                        <li key={file.path}>
                            {file.path} <span className="font-sans text-muted">{fileFates[file.fate]}</span>
                        </li>
                    ))}
                </ul>
            )}
            <p className="mt-1 text-xs text-muted">
                Read at <Hash value={audit.tip} length={10} />. Audits only report; they never change the rules.
            </p>
        </div>
    );
}

function ModelSection({
    run,
    gateway,
    requester,
    planTokens,
}: {
    run: AgentRun;
    gateway: GatewayRequest[];
    requester: string;
    planTokens: number | null;
}) {
    const refused = gateway.filter((request) => request.refused);
    return (
        <Section title="Model">
            <div className="rounded-lg border border-rule bg-white p-4 text-sm">
                {run.plan_token_limit !== null && (
                    <div className="mb-3">
                        <p className="mb-1.5 flex flex-wrap items-baseline justify-between gap-x-4">
                            <span>
                                Paid by <strong>{requester}</strong>&apos;s own ChatGPT plan
                            </span>
                            <span className="text-xs text-muted">
                                {tokens(planTokens ?? 0)} of {tokens(run.plan_token_limit)} tokens
                            </span>
                        </p>
                        <UsageBar
                            used={planTokens ?? 0}
                            limit={run.plan_token_limit}
                            label={`${tokens(planTokens ?? 0)} of the run's ${tokens(run.plan_token_limit)} tokens used`}
                        />
                    </div>
                )}
                <p>
                    Routed to <strong>{run.route}</strong>.{' '}
                    {run.plan_token_limit !== null
                        ? ''
                        : run.settled_at
                          ? `Charged $${(run.budget_spent_cents / 100).toFixed(2)} of the $${(run.budget_reserved_cents / 100).toFixed(2)} reserved.`
                          : `$${(run.budget_reserved_cents / 100).toFixed(2)} reserved.`}{' '}
                    {gateway.length} request{gateway.length === 1 ? '' : 's'} through the gateway
                    {refused.length > 0 && <span className="text-stop">, {refused.length} refused</span>}.
                </p>
                <ul className="mt-2 space-y-0.5 text-xs text-muted">
                    {(run.routing ?? []).map((considered) => (
                        <li key={considered.route}>
                            <span className={considered.passed ? '' : 'font-medium text-sign'}>{considered.route}</span>{' '}
                            ·{' '}
                            {considered.own_plan
                                ? 'the requester’s own plan'
                                : `estimate $${(considered.estimate_cents / 100).toFixed(2)}`}{' '}
                            · {considered.passed ?? 'chosen'}
                        </li>
                    ))}
                </ul>
                {refused.length > 0 && (
                    <ul className="mt-2 border-t border-rule pt-2 font-mono text-xs text-stop">
                        {refused.map((request) => (
                            <li key={request.id}>
                                {request.method} {request.path}: {request.refused}
                            </li>
                        ))}
                    </ul>
                )}
            </div>
        </Section>
    );
}
