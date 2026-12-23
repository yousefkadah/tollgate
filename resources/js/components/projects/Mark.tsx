import { Link } from '@inertiajs/react';

import { Icon } from '../icons';
import { about, useChoice } from './choice';

const sizes = {
    small: 'size-5 rounded text-[10px]',
    medium: 'size-7 rounded-md text-xs',
    large: 'size-11 rounded-xl text-base',
};
type Size = keyof typeof sizes;

/** A project's two letters on its color, the same wherever it is named. Its name always stands beside it. */
export function ProjectMark({ id, size = 'small' }: { id: number; size?: Size }) {
    const mark = useChoice().mark(id);
    return (
        <span
            aria-hidden="true"
            style={mark && { backgroundColor: mark.color }}
            className={`inline-flex shrink-0 items-center justify-center font-semibold text-white ${mark ? '' : 'bg-muted'} ${sizes[size]}`}
        >
            {mark?.letters ?? '?'}
        </span>
    );
}

/** Stands for every project at once. */
export function AllMark({ size = 'medium' }: { size?: Size }) {
    return (
        <span
            aria-hidden="true"
            className={`inline-flex shrink-0 items-center justify-center bg-tint text-sign ${sizes[size]}`}
        >
            <Icon name="layers" className={size === 'large' ? 'size-6' : 'size-4'} />
        </span>
    );
}

/** A project's mark and name in a line of a list, for one that is already a link. */
export function ProjectName({ id, name }: { id: number; name?: string | null }) {
    const { find } = useChoice();
    const said = name ?? find(id)?.name ?? `project ${id}`;
    return (
        <span className="inline-flex max-w-full min-w-0 items-center gap-1.5 align-middle">
            <ProjectMark id={id} />
            <span className="truncate font-medium text-ink">{said}</span>
        </span>
    );
}

/** The project a page about one thing belongs to, which leads to the project's own dashboard. */
export function ProjectLink({ id, name }: { id: number; name: string }) {
    const removed = useChoice().find(id)?.removed ?? false;
    if (removed) return <ProjectName id={id} name={name} />;
    return (
        <Link
            href={about('/dashboard', id)}
            title={`Everything in ${name}`}
            className="inline-flex max-w-full min-w-0 items-center gap-1.5 rounded-full border border-rule bg-white py-0.5 pr-2.5 pl-1 align-middle text-sm hover:border-sign hover:text-sign"
        >
            <ProjectMark id={id} />
            <span className="truncate font-medium">{name}</span>
        </Link>
    );
}
