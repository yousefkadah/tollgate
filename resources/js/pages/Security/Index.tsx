import { usePoll } from '@inertiajs/react';
import { useEffect } from 'react';

import Layout from '../../components/Layout';
import { type CheckedOwner, Checkups, type Whole } from '../../components/security/Checkups';
import { TopicCard } from '../../components/security/Points';
import { Simulator } from '../../components/security/Simulator';
import type { Topic } from '../../components/security/types';

const REFRESH_MS = 5000;

export default function Index({
    topics,
    organizations,
    checkup,
}: {
    topics: Topic[];
    organizations: CheckedOwner[];
    checkup: Whole | null;
}) {
    const waiting = organizations.some((organization) => organization.waiting);
    const { start, stop } = usePoll(REFRESH_MS, { only: ['organizations', 'checkup'] }, { autoStart: false });
    useEffect(() => {
        if (waiting) start();
        else stop();
        return stop;
    }, [waiting, start, stop]);
    // Whoever checked something came for how it stands. Before that, the picture says what this is.
    const checked = waiting || organizations.some((organization) => organization.checkups.length > 0);
    const checkups = organizations.map((organization) => (
        <Checkups
            key={organization.id}
            owner={organization}
            lists={topics}
            whole={checkup}
            named={organizations.length > 1}
        />
    ));
    return (
        <Layout title="Security">
            <h1 className="text-2xl font-semibold">Security</h1>
            <p className="mt-1 mb-6 max-w-2xl text-sm text-muted">
                Ready lists of what keeps a login, a super admin, a newsletter and more safe. Agents get them before
                they work, each change is held against them, and you can check a project you already have.
            </p>
            {checked && checkups}
            <Simulator lists={topics} />
            {!checked && checkups}
            <section aria-labelledby="lists">
                <h2 id="lists" className="mb-1 text-lg font-medium">
                    The lists
                </h2>
                <p className="mb-3 text-sm text-muted">Open one to read its points in plain words.</p>
                <div className="grid items-start gap-3 md:grid-cols-2">
                    {topics.map((topic) => (
                        <TopicCard key={topic.key} topic={topic} />
                    ))}
                </div>
            </section>
        </Layout>
    );
}
