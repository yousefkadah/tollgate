import { Link } from '@inertiajs/react';

import { Icon } from '../icons';
import { ProjectName } from '../projects/Mark';

/** The way on from rules that ask for proposals from production: to the projects that hear from there. */
export default function Listening({ projects }: { projects: { id: number; name: string }[] }) {
    if (projects.length === 0) return null;
    return (
        <div className="mb-6 rounded-xl bg-tint/60 p-4 text-sm">
            <p className="font-medium">These rules have Tollgate propose work from production.</p>
            <p className="mt-0.5 text-muted">It looks every hour. Open a project to have it look now.</p>
            <ul className="mt-3 flex flex-wrap gap-2">
                {projects.map(({ id, name }) => (
                    <li key={id} className="max-w-full">
                        <Link
                            href={`/projects/${id}/edit#signals`}
                            className="flex min-h-10 max-w-full items-center gap-2 rounded-lg border border-rule bg-white px-3 hover:border-sign"
                        >
                            <ProjectName id={id} name={name} />
                            <Icon name="arrow" className="size-3.5 text-sign" />
                        </Link>
                    </li>
                ))}
            </ul>
        </div>
    );
}
