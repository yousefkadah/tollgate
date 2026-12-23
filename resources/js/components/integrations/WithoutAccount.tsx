import { Link } from '@inertiajs/react';

import { Icon } from '../icons';
import { ProjectName } from '../projects/Mark';
import { type IntegrationRow, type Waiting, services } from './services';

/** Projects whose account was disconnected. Nothing runs in them until they have one again. */
export default function WithoutAccount({ projects, rows }: { projects: Waiting[]; rows: IntegrationRow[] }) {
    if (projects.length === 0) return null;
    return (
        <section aria-labelledby="without" className="rounded-2xl border border-l-8 border-stop bg-white p-5 shadow-sm">
            <h2 id="without" className="flex items-center gap-2 text-lg font-semibold">
                <Icon name="unplug" className="size-5 text-stop" />
                {projects.length === 1 ? 'A project has no account' : `${projects.length} projects have no account`}
            </h2>
            <p className="mt-1 text-sm text-muted">
                No run starts there and nothing is delivered. Connect that account again, or choose another.
            </p>
            <ul className="mt-4 divide-y divide-rule">
                {projects.map((project) => {
                    const { name } = services[project.provider];
                    return (
                        <li key={project.id} className="flex flex-wrap items-center gap-x-4 gap-y-2 py-2.5 text-sm">
                            <ProjectName id={project.id} name={project.name} />
                            <span className="order-last min-w-0 basis-full truncate font-mono text-xs text-muted sm:order-none sm:flex-1">
                                {project.repo}
                            </span>
                            {rows.some((row) => row.provider === project.provider) ? (
                                <Link
                                    href={`/projects/${project.id}/edit`}
                                    className="ml-auto inline-flex items-center gap-1.5 rounded-lg border border-sign px-3 py-1.5 font-medium text-sign hover:bg-sign hover:text-white"
                                >
                                    Choose its account
                                    <span className="sr-only"> for {project.name}</span>
                                </Link>
                            ) : (
                                <span className="text-xs text-muted">Connect {name} again, and it goes on</span>
                            )}
                        </li>
                    );
                })}
            </ul>
        </section>
    );
}
