import { Link } from '@inertiajs/react';

import type { ChangeGuide } from '../../types';
import { Icon } from '../icons';
import { Text } from './Text';

export interface UsingProject {
    id: number;
    name: string;
    how: string | null;
    /** Whether the guide's writer was told of it. */
    asked: boolean;
    may_start: boolean;
}

/** The projects that use the changed one, what the guide says the change means there, and the run that follows. */
export default function UsedBy({
    projects,
    affects,
    run,
    ready,
}: {
    projects: UsingProject[];
    /** `null` when no guide says. */
    affects: ChangeGuide['affects'];
    run: number;
    /** Whether the change is far enough for another to follow it. */
    ready: boolean;
}) {
    if (projects.length === 0) return null;
    const said = (name: string) => affects?.filter((one) => one.project === name) ?? [];
    const sorted = [...projects].sort((a, b) => said(b.name).length - said(a.name).length);
    return (
        <section aria-labelledby="used-by-title" className="mb-8">
            <h2 id="used-by-title" className="mb-3 text-lg font-medium">
                Projects that use this one
            </h2>
            <ul className="grid gap-3 md:grid-cols-2">
                {sorted.map((project) => {
                    const touched = said(project.name);
                    return (
                        <li
                            key={project.id}
                            className={`flex flex-col rounded-xl border bg-white p-4 text-sm shadow-sm ${touched.length > 0 ? 'border-amber' : 'border-rule'}`}
                        >
                            <div className="flex flex-wrap items-center gap-2">
                                <Icon name="chain" className="size-4 shrink-0 text-muted" />
                                <h3 className="min-w-0 flex-1 font-medium break-words">{project.name}</h3>
                                {touched.length > 0 && (
                                    <span className="rounded-full bg-amber px-2 py-0.5 text-xs font-medium">
                                        May need a change
                                    </span>
                                )}
                            </div>
                            {project.how && <p className="mt-1 text-muted">Uses it for: {project.how}</p>}
                            {touched.map((one, index) => (
                                <p key={index} className="mt-2">
                                    <Text text={one.text} />
                                </p>
                            ))}
                            {affects && project.asked && touched.length === 0 && (
                                <p className="mt-2 text-muted">The guide sees nothing to change here.</p>
                            )}
                            {ready && project.may_start && (
                                <Link
                                    href={`/runs/create?project_id=${project.id}&after=${run}`}
                                    className="mt-3 inline-flex min-h-10 items-center gap-1.5 self-start rounded-lg border border-rule px-3 font-medium text-sign hover:bg-paper"
                                >
                                    Start the run that follows there
                                    <Icon name="arrow" />
                                </Link>
                            )}
                        </li>
                    );
                })}
            </ul>
        </section>
    );
}
