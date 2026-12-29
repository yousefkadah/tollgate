import { Form, Link } from '@inertiajs/react';

import Layout, { Badge, Section } from '../../components/Layout';
import { Icon } from '../../components/icons';
import { Logo } from '../../components/logos';
import { Stepper, type StepperItem } from '../../components/progress';
import { ProjectLink } from '../../components/projects/Mark';
import {
    followUp,
    kindLabels,
    kindPaths,
    seenIn,
    signalName,
    sourceName,
    wayOut,
    whatWasRead,
} from '../../components/proposals';
import type { Blocked, Improvement } from '../../types';
import { AgentPicker, HiddenText } from '../Runs/Create';

interface Props {
    improvement: Improvement;
    project: { id: number; name: string };
    paths: { level: string; paths: string[] }[];
    /** Why nobody could write it, if so. It names the rules only for whoever may change them. */
    blocked: Blocked | null;
    agents: string[];
    canStart: boolean;
    canDismiss: boolean;
    decidedBy: string | null;
    mergedAt: string | null;
    followUpDays: number;
}

const day = (at: string) => new Date(at).toLocaleDateString();

/** Where a started proposal is, from its proposal to the follow-up after its merge. */
function steps(improvement: Improvement, mergedAt: string | null, followUpDays: number): StepperItem[] {
    const due = mergedAt ? new Date(new Date(mergedAt).getTime() + followUpDays * 86_400_000).toISOString() : null;
    return [
        { label: 'Proposed', detail: day(improvement.created_at), state: 'done' },
        {
            label: 'Started',
            detail: improvement.decided_at ? day(improvement.decided_at) : '',
            state: 'done',
        },
        mergedAt
            ? { label: 'Merged', detail: day(mergedAt), state: 'done' }
            : { label: 'Merged', detail: 'Not yet', state: 'current' },
        improvement.outcome === null
            ? {
                  label: 'Followed up',
                  detail: due ? `Due ${day(due)}` : `${followUpDays} days after the merge`,
                  state: mergedAt ? 'current' : 'waiting',
              }
            : {
                  label: improvement.outcome === 'came_back' ? 'Came back' : 'Stayed away',
                  detail: improvement.followed_up_at ? `Asked ${day(improvement.followed_up_at)}` : '',
                  state: 'done',
                  icon: improvement.outcome === 'came_back' ? 'reverted' : 'check',
                  warn: improvement.outcome === 'came_back',
              },
    ];
}

export default function Show({
    improvement,
    project,
    paths,
    blocked,
    agents,
    canStart,
    canDismiss,
    decidedBy,
    mergedAt,
    followUpDays,
}: Props) {
    return (
        <Layout title={`Proposal for ${improvement.reference}`}>
            <p className="flex flex-wrap items-center gap-2 text-sm text-muted">
                <Link href="/improvements" className="hover:underline">
                    Proposals
                </Link>
                / <ProjectLink id={improvement.project_id} name={project.name} />
            </p>
            <div className="mt-1 mb-6 flex flex-wrap items-center gap-3">
                <Logo service={improvement.provider} name={sourceName(improvement.provider)} size="size-10" />
                <h1 className="text-2xl font-semibold">
                    {kindLabels[improvement.kind]} for {signalName(improvement.provider, improvement.reference)}
                </h1>
                <Badge value={improvement.state} />
            </div>

            <Section title="The signal">
                <div className="flex items-start gap-3 rounded-xl border border-rule bg-white p-4 text-sm shadow-sm">
                    <span className="flex size-8 shrink-0 items-center justify-center rounded-full bg-tint text-sign">
                        <Icon name={improvement.provider === 'sentry' ? 'warning' : 'clock'} className="size-4" />
                    </span>
                    <div className="min-w-0">
                        <p className="font-medium">{improvement.title}</p>
                        <p className="mt-1 flex flex-wrap items-center gap-x-1.5 text-muted">
                            <Logo
                                service={improvement.provider}
                                name={sourceName(improvement.provider)}
                                bare
                                size="size-3.5"
                            />
                            {seenIn(improvement.provider)}
                            {improvement.url && (
                                <>
                                    {' · '}
                                    <a
                                        href={improvement.url}
                                        className="inline-flex items-center gap-1 text-sign hover:underline"
                                        target="_blank"
                                        rel="noreferrer"
                                    >
                                        open {improvement.reference}
                                        <Icon name="arrow" className="size-3.5" />
                                    </a>
                                </>
                            )}
                        </p>
                    </div>
                </div>
            </Section>

            <Section title="What the agent will read">
                <div className="rounded-xl border border-rule bg-white shadow-sm">
                    <pre className="p-4 font-sans text-sm whitespace-pre-wrap">{improvement.task}</pre>
                    <p className="flex items-start gap-2 border-t border-rule bg-paper/60 px-4 py-3 text-xs text-muted">
                        <Icon name="shadow" className="mt-px size-4 shrink-0" />
                        {whatWasRead(improvement.provider)}
                    </p>
                </div>
                {improvement.hidden.length > 0 && <HiddenText items={improvement.hidden} subject="signal" />}
            </Section>

            <Section title="What the run may change">
                {paths.length === 0 ? (
                    <p className="flex items-center gap-2 rounded-xl border border-dashed border-rule bg-white p-4 text-sm text-muted">
                        <Icon name="blocked" className="size-4 shrink-0" />
                        The rules in force no longer give {kindPaths[improvement.kind]} any paths
                        {improvement.state === 'proposed' ? ', so this proposal can’t start.' : '.'}
                    </p>
                ) : (
                    <div className="rounded-xl border border-rule bg-white text-sm shadow-sm">
                        <ul className="divide-y divide-rule/60">
                            {paths.map((level) => (
                                <li key={level.level} className="flex flex-wrap items-center gap-x-4 gap-y-2 px-4 py-3">
                                    <span className="flex w-40 items-center gap-2 font-medium">
                                        <Icon name="rules" className="size-4 text-sign" />
                                        {level.level}
                                    </span>
                                    <span className="flex flex-wrap gap-1.5">
                                        {level.paths.map((path) => (
                                            <code key={path} className="rounded bg-tint px-1.5 py-0.5 text-xs text-ink">
                                                {path}
                                            </code>
                                        ))}
                                    </span>
                                </li>
                            ))}
                        </ul>
                        {blocked ? (
                            <div className="flex flex-wrap items-center gap-x-4 gap-y-3 rounded-b-xl border-t border-amber/60 bg-amber/10 px-4 py-3">
                                <p className="flex min-w-0 flex-1 basis-60 items-start gap-2">
                                    <Icon name="blocked" className="mt-0.5 size-4 shrink-0" />
                                    <span>This proposal can’t start yet. {blocked.says}</span>
                                </p>
                                {blocked.rule_set !== null && (
                                    <Link
                                        href={wayOut(blocked).href}
                                        className="inline-flex min-h-10 items-center gap-2 rounded-lg bg-sign px-4 font-medium text-white hover:bg-sign-deep"
                                    >
                                        <Icon name="rules" />
                                        {wayOut(blocked).text}
                                    </Link>
                                )}
                            </div>
                        ) : (
                            <p className="flex items-start gap-2 border-t border-rule bg-paper/60 px-4 py-3 text-xs text-muted">
                                <Icon name="guard" className="mt-px size-4 shrink-0" />
                                Only paths every level allows, within the rules&apos; own writable paths. Protected
                                paths stay protected.
                            </p>
                        )}
                    </div>
                )}
            </Section>

            {improvement.state === 'started' && (
                <Section title="Whether it helped">
                    <div
                        className={`rounded-xl border bg-white p-5 text-sm shadow-sm ${improvement.outcome === 'came_back' ? 'border-amber/60' : 'border-rule'}`}
                    >
                        <Stepper items={steps(improvement, mergedAt, followUpDays)} />
                        <p className="mt-5 border-t border-rule pt-4">{followUp(improvement)}</p>
                        {improvement.outcome !== null && (
                            <p className="mt-1 text-xs text-muted">
                                Asked once, two weeks after the merge. Not seen again isn&apos;t proof of a fix: traffic
                                and other changes count too.
                            </p>
                        )}
                    </div>
                </Section>
            )}

            {improvement.state !== 'proposed' ? (
                <p className="flex flex-wrap items-center gap-2 rounded-xl border border-rule bg-white p-4 text-sm shadow-sm">
                    <span
                        className={`flex size-7 items-center justify-center rounded-full ${
                            improvement.state === 'started' ? 'bg-sign text-white' : 'bg-rule text-muted'
                        }`}
                        aria-hidden="true"
                    >
                        <Icon name={improvement.state === 'started' ? 'runs' : 'stop'} className="size-4" />
                    </span>
                    {improvement.state === 'started' ? 'Started' : 'Dismissed'}
                    {decidedBy && <> by {decidedBy}</>}.
                    {improvement.agent_run_id && (
                        <>
                            {' '}
                            <Link
                                href={`/runs/${improvement.agent_run_id}`}
                                className="inline-flex items-center gap-1 text-sign hover:underline"
                            >
                                Open run #{improvement.agent_run_id}
                                <Icon name="arrow" className="size-3.5" />
                            </Link>
                        </>
                    )}
                </p>
            ) : !canDismiss ? (
                <p className="flex items-center gap-2 rounded-xl border border-rule bg-white p-4 text-sm text-muted">
                    <Icon name="people" className="size-4 shrink-0" />
                    Only people who start runs can start or dismiss a proposal.
                </p>
            ) : (
                <div className="flex flex-wrap items-start gap-4">
                    {canStart && (
                        <Form
                            action={`/improvements/${improvement.id}/run`}
                            method="post"
                            className="flex-1 rounded-xl border border-rule bg-white p-5 shadow-sm"
                        >
                            {({ errors, processing }) => (
                                <>
                                    <input type="hidden" name="digest" value={improvement.digest} />
                                    <fieldset>
                                        <legend className="mb-2 text-sm font-medium">Agent</legend>
                                        <AgentPicker allowed={agents} />
                                    </fieldset>
                                    {improvement.hidden.length > 0 && (
                                        <label className="mt-4 flex items-start gap-2 text-sm">
                                            <input
                                                type="checkbox"
                                                name="acknowledge_hidden"
                                                value="1"
                                                className="mt-1"
                                            />
                                            <span>
                                                I have read the hidden text shown above. The agent won&apos;t see it.
                                            </span>
                                        </label>
                                    )}
                                    {Object.values(errors).map((error) => (
                                        <p key={error} className="mt-2 text-sm text-stop">
                                            {error}
                                        </p>
                                    ))}
                                    <button
                                        type="submit"
                                        disabled={processing}
                                        className="mt-5 flex items-center gap-2 rounded-lg bg-sign px-5 py-2.5 font-medium text-white shadow-sm hover:bg-sign-deep disabled:opacity-60"
                                    >
                                        <Icon name="build" />
                                        Start a build run
                                    </button>
                                </>
                            )}
                        </Form>
                    )}
                    <Form
                        action={`/improvements/${improvement.id}/dismissal`}
                        method="post"
                        className="rounded-xl border border-rule bg-white p-5 shadow-sm"
                    >
                        {({ processing }) => (
                            <button
                                type="submit"
                                disabled={processing}
                                className="flex items-center gap-1.5 rounded-lg border border-rule px-4 py-2 hover:bg-paper disabled:opacity-60"
                            >
                                <Icon name="stop" className="size-4" />
                                Dismiss
                            </button>
                        )}
                    </Form>
                </div>
            )}
        </Layout>
    );
}
