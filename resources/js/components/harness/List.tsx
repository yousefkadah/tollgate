import { Link } from '@inertiajs/react';

import { Icon } from '../icons';
import { ProjectMark } from '../projects/Mark';
import { about } from '../projects/choice';
import { byLength, count } from './story';
import type { Length } from './types';

/** Every project, those whose instructions are too long first. */
export function ProjectList({
    projects,
    lengths,
}: {
    projects: { id: number; name: string }[];
    lengths: Length[] | undefined;
}) {
    const longest = Math.max(1, ...(lengths ?? []).map((one) => one.longest?.characters ?? 0));
    return (
        <ul className="mb-10 divide-y divide-rule overflow-hidden rounded-2xl border border-rule bg-white shadow-sm">
            {byLength(projects, lengths ?? []).map((project) => {
                const length = lengths?.find((one) => one.project_id === project.id);
                const file = length?.longest;
                return (
                    <li key={project.id}>
                        <Link
                            href={about('/harness', project.id)}
                            className="flex min-h-18 flex-wrap items-center gap-x-4 gap-y-2 px-4 py-3 hover:bg-paper/60 sm:flex-nowrap sm:px-5"
                        >
                            <ProjectMark id={project.id} size="medium" />
                            <span className="min-w-0 flex-1 truncate font-medium sm:max-w-60">{project.name}</span>
                            {file && (
                                <span
                                    className={`flex shrink-0 items-center gap-1.5 rounded-full px-3 py-1 text-xs font-medium sm:order-1 ${file.over ? 'bg-amber/25' : 'bg-good/20'}`}
                                >
                                    <Icon name={file.over ? 'warning' : 'check'} className="size-3.5" />
                                    {file.over ? 'Too long for an agent' : 'Fits'}
                                </span>
                            )}
                            <Icon name="arrow" className="size-4 text-muted sm:order-last" />
                            <span className="w-full min-w-0 text-sm sm:w-auto sm:flex-1">
                                {file ? (
                                    <>
                                        <span className="mb-1 flex flex-wrap items-baseline justify-between gap-x-3 text-xs">
                                            <code className="break-all">{file.path}</code>
                                            <span className="text-muted">{count(file.characters, 'character')}</span>
                                        </span>
                                        <span aria-hidden="true" className="block h-2 rounded bg-paper">
                                            <span
                                                className={`block h-full min-w-1 rounded ${file.over ? 'bg-amber' : 'bg-sign'}`}
                                                style={{ width: `${(file.characters / longest) * 100}%` }}
                                            />
                                        </span>
                                    </>
                                ) : (
                                    <span className="text-xs text-muted">{instead(length)}</span>
                                )}
                            </span>
                        </Link>
                    </li>
                );
            })}
        </ul>
    );
}

function instead(length: Length | undefined): string {
    if (!length) return 'Reading its files…';
    if (length.problem) return 'Tollgate can’t read it. Open it to see why.';
    return length.read ? 'No instructions for agents' : 'Open it to read its files';
}
