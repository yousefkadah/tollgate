import { Form, Link } from '@inertiajs/react';

import Layout, { Badge, Section } from '../../components/Layout';
import type { Improvement } from '../../types';
import { HiddenText } from '../Runs/Create';

interface Props {
    improvement: Improvement;
    project: { id: number; name: string };
    paths: { level: string; paths: string[] }[];
    agents: string[];
    canStart: boolean;
    decidedBy: string | null;
}

const agentLabels: Record<string, string> = {
    command: "The project's own command",
    'claude-code': 'Claude Code (Anthropic route)',
    codex: 'Codex CLI (OpenAI route)',
    gemini: 'Gemini CLI (Google route)',
    acp: "ACP agent (the project's command)",
};

export default function Show({ improvement, project, paths, agents, canStart, decidedBy }: Props) {
    return (
        <Layout title={`Proposal for ${improvement.reference}`}>
            <p className="text-sm text-muted">
                <Link href="/improvements" className="hover:underline">
                    Proposals
                </Link>{' '}
                / {project.name}
            </p>
            <div className="mt-1 mb-6 flex flex-wrap items-center gap-3">
                <h1 className="text-2xl font-semibold">Regression test for {improvement.reference}</h1>
                <Badge value={improvement.state} />
            </div>

            <Section title="The signal">
                <div className="rounded-lg border border-rule bg-white p-4 text-sm">
                    <p className="font-medium">{improvement.title}</p>
                    <p className="mt-1 text-muted">
                        Resolved in Sentry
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
                    <p className="mt-3 text-xs text-muted">
                        Tollgate wrote this from the error, where it happened, how often, and the application&apos;s own
                        stack frames. Variables, source lines, request data and users are never read. Error messages can
                        carry text someone chose, so read it before starting.
                    </p>
                </div>
                {improvement.hidden.length > 0 && <HiddenText items={improvement.hidden} subject="signal" />}
            </Section>

            <Section title="What the run may change">
                {paths.length === 0 ? (
                    <p className="rounded-lg border border-dashed border-rule bg-white p-4 text-sm text-muted">
                        The rules in force no longer give test proposals any paths, so this proposal can&apos;t start.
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
