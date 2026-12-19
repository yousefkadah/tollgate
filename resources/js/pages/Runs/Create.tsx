import { Form, Link, router } from '@inertiajs/react';
import { useState } from 'react';

import Layout, { Section } from '../../components/Layout';
import type { Project, Provider, TicketSource } from '../../types';

interface Props {
    projects: Project[];
    preview: { project_id: number | null; provider: Provider | null; reference: string | null };
    ticket: TicketSource | null;
    agentText: string | null;
    previewError: string | null;
}

const providers: { value: Provider; label: string; example: string }[] = [
    { value: 'github', label: 'GitHub issue', example: 'owner/repo#12' },
    { value: 'gitlab', label: 'GitLab issue', example: 'group/project#12' },
    { value: 'jira', label: 'Jira issue', example: 'ABC-12' },
    { value: 'linear', label: 'Linear issue', example: 'ENG-12' },
];

export default function Create({ projects, preview, ticket, agentText, previewError }: Props) {
    const [projectId, setProjectId] = useState<number | undefined>(preview.project_id ?? projects[0]?.id);
    const [provider, setProvider] = useState<Provider>(preview.provider ?? 'github');
    const [reference, setReference] = useState(preview.reference ?? '');
    const fromTicket = ticket !== null;

    const loadTicket = () =>
        router.get(
            '/runs/create',
            { project_id: projectId, provider, reference },
            { preserveState: true, preserveScroll: true },
        );

    if (projects.length === 0) {
        return (
            <Layout title="Start a run">
                <p className="rounded border border-dashed border-rule bg-white p-8 text-center text-muted">
                    You have no projects you can start runs on. Add one with{' '}
                    <code className="font-mono">tollgate:project</code>.
                </p>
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
            <h1 className="mt-1 mb-6 text-2xl font-semibold">Start a run</h1>

            <Section title="From a ticket">
                <div className="flex flex-wrap items-end gap-3 rounded-lg border border-rule bg-white p-4">
                    <div>
                        <label htmlFor="preview_project" className="mb-1 block text-sm">
                            Project
                        </label>
                        <select
                            id="preview_project"
                            value={projectId}
                            onChange={(e) => setProjectId(Number(e.target.value))}
                            className="rounded border border-rule px-3 py-2"
                        >
                            {projects.map((project) => (
                                <option key={project.id} value={project.id}>
                                    {project.name}
                                </option>
                            ))}
                        </select>
                    </div>
                    <div>
                        <label htmlFor="provider" className="mb-1 block text-sm">
                            Tracker
                        </label>
                        <select
                            id="provider"
                            value={provider}
                            onChange={(e) => setProvider(e.target.value as Provider)}
                            className="rounded border border-rule px-3 py-2"
                        >
                            {providers.map((p) => (
                                <option key={p.value} value={p.value}>
                                    {p.label}
                                </option>
                            ))}
                        </select>
                    </div>
                    <div className="grow">
                        <label htmlFor="reference" className="mb-1 block text-sm">
                            Ticket
                        </label>
                        <input
                            id="reference"
                            value={reference}
                            onChange={(e) => setReference(e.target.value)}
                            placeholder={providers.find((p) => p.value === provider)?.example}
                            className="w-full rounded border border-rule px-3 py-2 font-mono"
                        />
                    </div>
                    <button
                        type="button"
                        onClick={loadTicket}
                        className="rounded border border-rule px-4 py-2 hover:bg-paper"
                    >
                        Load ticket
                    </button>
                </div>
                {previewError && <p className="mt-2 text-sm text-stop">{previewError}</p>}
            </Section>

            {ticket && (
                <Section title="What the agent will read">
                    <div className="rounded-lg border border-rule bg-white p-4">
                        <p className="mb-2 text-sm text-muted">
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

            <Form action="/runs" method="post" className="rounded-lg border border-rule bg-white p-5">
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
                                    Or describe the task
                                </label>
                                <textarea
                                    id="ticket"
                                    name="ticket"
                                    rows={6}
                                    className="mb-1 w-full rounded border border-rule p-3 text-sm"
                                />
                            </>
                        )}
                        {errors.ticket && <p className="text-sm text-stop">{errors.ticket}</p>}
                        {errors.ticket_reference && <p className="text-sm text-stop">{errors.ticket_reference}</p>}

                        <div className="mt-4 flex flex-wrap gap-4">
                            <div>
                                <label htmlFor="mode" className="mb-1 block text-sm">
                                    Mode
                                </label>
                                <select
                                    id="mode"
                                    name="mode"
                                    defaultValue="build"
                                    className="rounded border border-rule px-3 py-2"
                                >
                                    <option value="analyze">Analyze: report findings, change nothing</option>
                                    <option value="assist">Assist: change and verify, deliver nothing</option>
                                    <option value="build">Build: change, verify, and deliver after approval</option>
                                </select>
                            </div>
                            <div>
                                <label htmlFor="agent" className="mb-1 block text-sm">
                                    Agent
                                </label>
                                <select
                                    id="agent"
                                    name="agent"
                                    defaultValue="command"
                                    className="rounded border border-rule px-3 py-2"
                                >
                                    <option value="command">The project's own command</option>
                                    <option value="claude-code">Claude Code (Anthropic route)</option>
                                    <option value="codex">Codex CLI (OpenAI route)</option>
                                    <option value="gemini">Gemini CLI (Google route)</option>
                                    <option value="acp">ACP agent (the project's command)</option>
                                </select>
                            </div>
                            <div>
                                <label htmlFor="base_ref" className="mb-1 block text-sm">
                                    Start from (default branch if empty)
                                </label>
                                <input
                                    id="base_ref"
                                    name="base_ref"
                                    className="rounded border border-rule px-3 py-2 font-mono"
                                />
                            </div>
                        </div>
                        {Object.entries(errors)
                            .filter(([field]) => ['mode', 'agent', 'base_ref', 'project_id'].includes(field))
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

                        <button
                            type="submit"
                            disabled={processing}
                            className="mt-5 rounded bg-sign px-4 py-2 font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                        >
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
