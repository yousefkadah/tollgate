import { Link } from '@inertiajs/react';

import { Icon } from '../icons';
import { useChoice } from '../projects/choice';
import { type Source, heardAt } from '../projects/hears';
import { ProjectName } from '../projects/Mark';
import { services } from './services';

/** The projects that don't hear from a service yet, each with the way to say what is its own there. */
export default function HeardBy({
    source,
    organization,
    projects,
}: {
    source: Source;
    organization: number;
    /** Those that hear from it. */
    projects: { id: number }[];
}) {
    const others = useChoice().projects.filter(
        (one) => one.organization_id === organization && !projects.some(({ id }) => id === one.id),
    );
    if (others.length === 0) {
        return projects.length > 0 ? null : <p className="mt-4 text-sm text-muted">There is no project yet.</p>;
    }
    const { name } = services[source];
    const list = (
        <ul className="mt-3 flex flex-wrap gap-2">
            {others.map((project) => (
                <li key={project.id} className="max-w-full">
                    <Link
                        href={`/projects/${project.id}/edit?signals=${source}#signals`}
                        className="flex min-h-10 max-w-full items-center gap-2 rounded-lg border border-rule bg-white px-3 text-sm hover:border-sign"
                    >
                        <ProjectName id={project.id} name={project.name} />
                        <Icon name="arrow" className="size-3.5 text-sign" />
                    </Link>
                </li>
            ))}
        </ul>
    );
    if (projects.length > 0) {
        return (
            <details className="mt-4 text-sm">
                <summary className="cursor-pointer text-sign">Use it for another project</summary>
                {list}
            </details>
        );
    }
    return (
        <div className="mt-4 rounded-xl bg-tint/60 p-4 text-sm">
            <p className="font-medium">Which of your projects is it for?</p>
            <p className="mt-0.5 text-muted">
                Press one, then choose its {heardAt[source].place}
                {source === 'sentry' ? '' : ` at ${name}`}.
            </p>
            {list}
        </div>
    );
}
