import { Link } from '@inertiajs/react';
import { useState } from 'react';

import Layout from '../../components/Layout';
import { Icon } from '../../components/icons';
import { FilterTabs, StatTile } from '../../components/overview';
import type { RuleSet, RuleVersion } from '../../types';

interface Replay {
    run_id: number;
    ticket: string;
    passed_then: boolean;
    passes_now: boolean;
    violations: string[];
}

type Change = 'blocked' | 'allowed' | 'same';

const changeOf = (replay: Replay): Change =>
    replay.passed_then === replay.passes_now ? 'same' : replay.passes_now ? 'allowed' : 'blocked';

/** Whether a run passed, as a small labelled chip. */
function Verdict({ passed }: { passed: boolean }) {
    return (
        <span
            className={`inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-xs font-medium ${
                passed ? 'bg-good/60 text-ink' : 'bg-stop/15 text-stop'
            }`}
        >
            <Icon name={passed ? 'check' : 'blocked'} className="size-3" />
            {passed ? 'Allowed' : 'Stopped'}
        </span>
    );
}

export default function ReplayPage({
    ruleSet,
    version,
    replays,
}: {
    ruleSet: RuleSet;
    version: RuleVersion;
    replays: Replay[];
}) {
    const [filter, setFilter] = useState<Change | 'all'>('all');
    const count = (change: Change) => replays.filter((replay) => changeOf(replay) === change).length;
    const shown = filter === 'all' ? replays : replays.filter((replay) => changeOf(replay) === filter);

    return (
        <Layout title={`Replay ${ruleSet.name} v${version.number}`}>
            <p className="text-sm text-muted">
                <Link href={`/rule-versions/${version.id}`} className="hover:underline">
                    {ruleSet.name} v{version.number}
                </Link>{' '}
                / replay
            </p>
            <h1 className="mt-1 text-2xl font-semibold">Replay against the last 30 days</h1>
            <p className="mt-1 mb-6 text-sm text-muted">
                Each run in the last 30 days that this rule set applies to, held to this version: whether its project’s
                code may be worked on at all, and what it changed. No agent runs again and nothing is changed.
            </p>

            <div className="mb-4 grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                <StatTile
                    icon="reverted"
                    color="bg-sign"
                    label="Replayed"
                    value={replays.length}
                    note="Runs with changes in the last 30 days"
                />
                <StatTile
                    icon="blocked"
                    color="bg-stop"
                    label="Would now be stopped"
                    value={count('blocked')}
                    note="Allowed then, stopped under this version"
                    active={filter === 'blocked'}
                    onClick={() => setFilter(filter === 'blocked' ? 'all' : 'blocked')}
                />
                <StatTile
                    icon="connected"
                    color="bg-good"
                    label="Would now be allowed"
                    value={count('allowed')}
                    note="Stopped then, allowed under this version"
                    active={filter === 'allowed'}
                    onClick={() => setFilter(filter === 'allowed' ? 'all' : 'allowed')}
                />
                <StatTile
                    icon="check"
                    color="bg-ink"
                    label="Unchanged"
                    value={count('same')}
                    note="The same verdict either way"
                    active={filter === 'same'}
                    onClick={() => setFilter(filter === 'same' ? 'all' : 'same')}
                />
            </div>

            <FilterTabs
                tabs={[
                    { key: 'all', label: 'All', count: replays.length },
                    { key: 'blocked', label: 'Now stopped', count: count('blocked') },
                    { key: 'allowed', label: 'Now allowed', count: count('allowed') },
                    { key: 'same', label: 'Unchanged', count: count('same') },
                ]}
                value={filter}
                onChange={setFilter}
            />

            {shown.length === 0 ? (
                <p className="rounded-xl border border-dashed border-rule bg-white p-8 text-center text-sm text-muted">
                    {replays.length === 0 ? 'No runs in the last 30 days to replay.' : 'No runs here.'}
                </p>
            ) : (
                <ul className="divide-y divide-rule rounded-xl border border-rule bg-white shadow-sm">
                    {shown.map((replay) => {
                        const change = changeOf(replay);
                        return (
                            <li
                                key={replay.run_id}
                                className={`flex flex-wrap items-start justify-between gap-x-6 gap-y-2 border-l-4 px-4 py-3 ${
                                    change === 'blocked'
                                        ? 'border-l-stop'
                                        : change === 'allowed'
                                          ? 'border-l-good'
                                          : 'border-l-transparent'
                                }`}
                            >
                                <div className="min-w-0">
                                    <Link
                                        href={`/runs/${replay.run_id}`}
                                        className="font-medium text-sign hover:underline"
                                    >
                                        #{replay.run_id} {replay.ticket}
                                    </Link>
                                    {replay.violations.length > 0 && (
                                        <p className="mt-0.5 font-mono text-xs text-muted">
                                            {replay.violations.join('; ')}
                                        </p>
                                    )}
                                </div>
                                <div className="flex items-center gap-2 text-xs text-muted">
                                    <span>Then</span>
                                    <Verdict passed={replay.passed_then} />
                                    <Icon name="arrow" className="size-3.5" />
                                    <span>Now</span>
                                    <Verdict passed={replay.passes_now} />
                                </div>
                            </li>
                        );
                    })}
                </ul>
            )}
        </Layout>
    );
}
