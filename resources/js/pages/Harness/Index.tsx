import { Link } from '@inertiajs/react';

import Layout from '../../components/Layout';
import { ProjectList } from '../../components/harness/List';
import { Road } from '../../components/harness/Road';
import { Together } from '../../components/harness/Together';
import type { Files, Harness, Length } from '../../components/harness/types';
import { Icon } from '../../components/icons';

interface Props {
    projects: { id: number; name: string }[];
    /** The one the page is about, if it is about one. */
    harness: Harness | null;
    /** Read from the repository once the page is there. */
    files?: Files | null;
    lengths?: Length[] | null;
}

export default function Index({ projects, harness, files, lengths }: Props) {
    return (
        <Layout title="Agents">
            {!harness?.ways.length && (
                <div className="mb-6 max-w-3xl">
                    <h1 className="text-2xl font-semibold">
                        {harness ? `What an agent gets on ${harness.project.name}` : 'What your agents get'}
                    </h1>
                    {!harness && projects.length > 0 && (
                        <p className="mt-2 text-sm text-muted">
                            What they read, what they can do, what is closed to them and who checks them. Choose a
                            project.
                        </p>
                    )}
                </div>
            )}
            {harness && !harness.readable && (
                <Nothing>
                    The rules of {harness.project.name} can’t be read, so no agent starts there.{' '}
                    <Link href="/rule-sets" className="text-sign hover:underline">
                        See the rules
                    </Link>
                </Nothing>
            )}
            {harness?.readable && harness.ways.length === 0 && (
                <Nothing>
                    The rules let no agent work on {harness.project.name}.{' '}
                    <Link href="/rule-sets" className="text-sign hover:underline">
                        See the rules
                    </Link>
                </Nothing>
            )}
            {harness && <Road key={harness.project.id} harness={harness} files={files ?? undefined} />}
            {!harness && projects.length > 0 && <ProjectList projects={projects} lengths={lengths ?? undefined} />}
            {projects.length > 0 && (
                <Together start={harness?.may_start ? `/runs/create?project_id=${harness.project.id}` : null} />
            )}
            {projects.length === 0 && (
                <Nothing>
                    There is no project yet.{' '}
                    <Link href="/projects" className="text-sign hover:underline">
                        Add one
                    </Link>
                </Nothing>
            )}
        </Layout>
    );
}

function Nothing({ children }: { children: React.ReactNode }) {
    return (
        <p className="flex items-start gap-3 rounded-xl border border-dashed border-rule bg-white p-6 text-sm">
            <Icon name="folder" className="mt-0.5 size-4 text-muted" />
            <span>{children}</span>
        </p>
    );
}
