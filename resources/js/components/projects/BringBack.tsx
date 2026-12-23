import { router } from '@inertiajs/react';

import type { Project } from '../../types';
import { Icon } from '../icons';

/** Brings a removed project back as it was. */
export default function BringBack({ project }: { project: Project }) {
    return (
        <button
            type="button"
            onClick={() => router.post(`/projects/${project.id}/restoration`)}
            className="flex min-h-10 shrink-0 items-center gap-2 rounded-lg border border-rule bg-white px-4 text-sm font-medium text-sign hover:border-sign"
        >
            <Icon name="retry" />
            Bring it back
            <span className="sr-only">: {project.name}</span>
        </button>
    );
}
