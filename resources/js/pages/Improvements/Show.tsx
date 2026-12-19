import { Form, Link } from '@inertiajs/react';

import Layout, { Badge, Section } from '../../components/Layout';
import { followUp, kindLabels, kindPaths, seenIn, signalName, whatWasRead } from '../../components/proposals';
import type { Improvement } from '../../types';
import { HiddenText } from '../Runs/Create';

interface Props {
    improvement: Improvement;
    project: { id: number; name: string };
    paths: { level: string; paths: string[] }[];
    agents: string[];
    canStart: boolean;
    decidedBy: string | null;
    mergedAt: string | null;
    followUpDays: number;
}

interface Step {
    label: string;
    detail: string;
    state: 'done' | 'current' | 'waiting';
    icon?: string;
    warn?: boolean;
}

const day = (at: string) => new Date(at).toLocaleDateString();

/** Where a started proposal is, from its proposal to the follow-up after its merge. */
function steps(improvement: Improvement, mergedAt: string | null, followUpDays: number): Step[] {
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
                  icon: improvement.outcome === 'came_back' ? '↺' : '✓',
                  warn: improvement.outcome === 'came_back',
              },
    ];
}

function Stepper({ items }: { items: Step[] }) {
    return (
        <ol className="flex items-start">
            {items.map((step, index) => (
                <li key={step.label} className="relative flex flex-1 flex-col items-center text-center">
                    {index > 0 && (
                        <span
                            className={`absolute top-3.5 right-1/2 h-0.5 w-full -translate-y-1/2 ${step.state === 'waiting' ? 'bg-rule' : 'bg-sign'}`}
                            aria-hidden="true"
                        />
                    )}
                    <span
                        className={`relative z-10 flex size-7 items-center justify-center rounded-full text-sm font-semibold ${
                            step.state === 'done'
                                ? step.warn
                                    ? 'bg-amber text-ink'
                                    : 'bg-sign text-white'
                                : step.state === 'current'
                                  ? 'border-2 border-sign bg-white text-sign'
                                  : 'border-2 border-rule bg-white text-muted'
                        }`}
                    >
                        {step.state === 'done' ? (step.icon ?? '✓') : index + 1}
                        {step.state === 'current' && (
                            <span className="absolute inset-0 animate-ping rounded-full border-2 border-sign opacity-30" />
                        )}
                    </span>
                    <span className="mt-2 text-sm font-medium">{step.label}</span>
                    <span className="text-xs text-muted">{step.detail}</span>
                </li>
            ))}
        </ol>
    );
}

const agentLabels: Record<string, string> = {
    command: "The project's own command",
    'claude-code': 'Claude Code (Anthropic route)',
    codex: 'Codex CLI (OpenAI route)',
    gemini: 'Gemini CLI (Google route)',
    acp: "ACP agent (the project's command)",
};

export default function Show({
    improvement,
    project,
    paths,
    agents,
    canStart,
    decidedBy,
    mergedAt,
    followUpDays,
}: Props) {
    return (
        <Layout title={`Proposal for ${improvement.reference}`}>
            <p className="text-sm text-muted">
                <Link href="/improvements" className="hover:underline">
                    Proposals
                </Link>{' '}
                / {project.name}
            </p>
            <div className="mt-1 mb-6 flex flex-wrap items-center gap-3">
                <h1 className="text-2xl font-semibold">
                    {kindLabels[improvement.kind]} for {signalName(improvement.provider, improvement.reference)}
                </h1>
                <Badge value={improvement.state} />
            </div>

            <Section title="The signal">
                <div className="rounded-lg border border-rule bg-white p-4 text-sm">
                    <p className="font-medium">{improvement.title}</p>
                    <p className="mt-1 text-muted">
                        {seenIn(improvement.provider)}
                        {improvement.url && (
                            <>
                                {' · '}
                                <a
                                    href={improvement.url}
                                    className="text-sign hover:underline"
                                    target="_blank"
                                    rel="noreferrer"
                                >
                                    open {improvement.reference}
                                </a>
                            </>
                        )}
                    </p>
                </div>
            </Section>

            <Section title="What the agent will read">
                <div className="rounded-lg border border-rule bg-white p-4">
                    <pre className="font-sans text-sm whitespace-pre-wrap">{improvement.task}</pre>
                    <p className="mt-3 text-xs text-muted">{whatWasRead(improvement.provider)}</p>
                </div>
                {improvement.hidden.length > 0 && <HiddenText items={improvement.hidden} subject="signal" />}
            </Section>

            <Section title="What the run may change">
                {paths.length === 0 ? (
                    <p className="rounded-lg border border-dashed border-rule bg-white p-4 text-sm text-muted">
                        The rules in force no longer give {kindPaths[improvement.kind]} any paths
                        {improvement.state === 'proposed' ? ', so this proposal can’t start.' : '.'}
                    </p>
                ) : (
                    <div className="rounded-lg border border-rule bg-white p-4 text-sm">
                        <p className="mb-2 text-muted">
                            Only paths every level below allows, within the rules&apos; own writable paths. Protected
                            paths stay protected.
                        </p>
                        <ul className="space-y-1">
                            {paths.map((level) => (
                                <li key={level.level}>
                                    <span className="font-medium">{level.level}</span>:{' '}
                                    <span className="font-mono text-xs">{level.paths.join(', ')}</span>
                                </li>
                            ))}
                        </ul>
                    </div>
                )}
            </Section>

            {improvement.state === 'started' && (
                <Section title="Whether it helped">
                    <div
                        className={`rounded-lg border bg-white p-5 text-sm ${improvement.outcome === 'came_back' ? 'border-amber/60' : 'border-rule'}`}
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
                <p className="rounded-lg border border-rule bg-white p-4 text-sm">
                    {improvement.state === 'started' ? 'Started' : 'Dismissed'}
                    {decidedBy && <> by {decidedBy}</>}.
                    {improvement.agent_run_id && (
                        <>
                            {' '}
                            <Link href={`/runs/${improvement.agent_run_id}`} className="text-sign hover:underline">
                                Open run #{improvement.agent_run_id}
                            </Link>
                        </>
                    )}
                </p>
            ) : !canStart ? (
                paths.length > 0 && (
                    <p className="rounded-lg border border-rule bg-white p-4 text-sm text-muted">
                        Only people who start runs can start or dismiss a proposal.
                    </p>
                )
            ) : (
                canStart && (
                    <div className="flex flex-wrap items-start gap-4">
                        <Form
                            action={`/improvements/${improvement.id}/run`}
                            method="post"
                            className="flex-1 rounded-lg border border-rule bg-white p-5"
                        >
                            {({ errors, processing }) => (
                                <>
                                    <input type="hidden" name="digest" value={improvement.digest} />
                                    <label htmlFor="agent" className="mb-1 block text-sm">
                                        Agent
                                    </label>
                                    <select
                                        id="agent"
                                        name="agent"
                                        defaultValue={agents[0]}
                                        className="rounded border border-rule px-3 py-2"
                                    >
                                        {agents.map((agent) => (
                                            <option key={agent} value={agent}>
                                                {agentLabels[agent] ?? agent}
                                            </option>
                                        ))}
                                    </select>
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
                                        className="mt-5 rounded bg-sign px-4 py-2 font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                                    >
                                        Start a build run
                                    </button>
                                </>
                            )}
                        </Form>
                        <Form
                            action={`/improvements/${improvement.id}/dismissal`}
                            method="post"
                            className="rounded-lg border border-rule bg-white p-5"
                        >
                            {({ processing }) => (
                                <button
                                    type="submit"
                                    disabled={processing}
                                    className="rounded border border-rule px-4 py-2 hover:bg-paper disabled:opacity-60"
                                >
                                    Dismiss
                                </button>
                            )}
                        </Form>
                    </div>
                )
            )}
        </Layout>
    );
}
