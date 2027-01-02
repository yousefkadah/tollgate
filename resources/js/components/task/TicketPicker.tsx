import { useState } from 'react';

import type { Project, Provider, TicketSource } from '../../types';
import { Icon } from '../icons';
import { Logo } from '../logos';
import TaskPicker from './TaskPicker';
import type { System } from './tasks';

const providers: { value: Provider; label: string; name: string; example: string }[] = [
    { value: 'github', label: 'GitHub issue', name: 'GitHub', example: 'owner/repo#12' },
    { value: 'gitlab', label: 'GitLab issue', name: 'GitLab', example: 'group/project#12' },
    { value: 'jira', label: 'Jira issue', name: 'Jira', example: 'ABC-12' },
    { value: 'linear', label: 'Linear issue', name: 'Linear', example: 'ENG-12' },
];

/** Picks a ticket in a tracker one of `projects` is connected to, or in a system its organization built itself. */
export function TicketPicker({
    projects,
    systems,
    project,
    pickProject,
    from,
    ticket,
    load,
}: {
    projects: Project[];
    systems: Record<number, System>;
    /** The project whose connections are used. */
    project: number | undefined;
    pickProject: (id: number) => void;
    /** What the address names. */
    from: { provider: Provider | null; reference: string | null };
    /** The one that is loaded. */
    ticket: TicketSource | null;
    load: (provider: Provider, reference: string) => void;
}) {
    const system = project === undefined ? undefined : systems[project];
    const [picked, setPicked] = useState<Provider | null>(from.provider);
    const [reference, setReference] = useState(from.reference ?? '');
    // Whoever has a system of their own keeps their tasks there.
    const provider: Provider =
        picked && (picked !== 'own_system' || system) ? picked : system ? 'own_system' : 'github';
    const trackers = [...(system ? [{ value: 'own_system' as const, name: system.name }] : []), ...providers];
    const tracker = providers.find((one) => one.value === provider);
    return (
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
                        value={project}
                        onChange={(e) => pickProject(Number(e.target.value))}
                        className="rounded-lg border border-rule px-3 py-2"
                    >
                        {projects.map((one) => (
                            <option key={one.id} value={one.id}>
                                {one.name}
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
                            onClick={() => load(provider, reference)}
                            className="flex items-center gap-1.5 rounded-lg border border-rule px-4 py-2 hover:bg-paper"
                        >
                            Load ticket
                            <Icon name="arrow" className="size-4" />
                        </button>
                    </>
                )}
            </div>
            {provider === 'own_system' && system && project !== undefined && (
                <TaskPicker
                    key={system.name}
                    project={project}
                    system={system}
                    chosen={ticket?.provider === 'own_system' ? ticket.reference : null}
                    pick={(reference) => load(provider, reference)}
                />
            )}
        </div>
    );
}
