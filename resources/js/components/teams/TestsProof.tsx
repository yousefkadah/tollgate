import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import type { StoredReport, TestsAlone } from '../../types';
import { Icon, type IconName } from '../icons';
import { proofs, verdict } from './scenes';

const tones = {
    now: { box: 'border-live/50 bg-live/10', badge: 'bg-white text-live-deep ring-2 ring-live', icon: 'progress' },
    good: { box: 'border-sign/40 bg-tint/60', badge: 'bg-sign text-white', icon: 'check' },
    warn: { box: 'border-amber/60 bg-amber/10', badge: 'bg-amber text-ink', icon: 'warning' },
} satisfies Record<string, { box: string; badge: string; icon: IconName }>;

/**
 * What the new tests prove: the checks that fail on them without the code, and what the same
 * checks say once the code is there.
 */
export function TestsProof({
    tests,
    report,
    link = false,
}: {
    tests: TestsAlone;
    report: StoredReport | null;
    /** Whether to offer the way to what the test writer said. */
    link?: boolean;
}) {
    const found = proofs(tests, report);
    const { tone, title, text } = verdict(tests, found);
    const look = tones[tone];
    return (
        <div className={`flex flex-wrap items-center gap-x-5 gap-y-3 rounded-xl border p-3 text-sm ${look.box}`}>
            <span
                className={`flex size-9 shrink-0 items-center justify-center rounded-full ${look.badge} ${tests.state === 'trying' ? 'motion-safe:animate-pulse' : ''}`}
            >
                <Icon name={look.icon} className="size-5" />
            </span>
            <div className="min-w-0 flex-1 basis-60">
                <p className="font-medium">{title}</p>
                <p className="mt-0.5 break-words text-muted">
                    {text}{' '}
                    {link && (
                        <Link
                            href={`/runs/${tests.run}`}
                            className="font-medium whitespace-nowrap text-sign hover:underline"
                        >
                            See the test writer
                        </Link>
                    )}
                </p>
            </div>
            {found.length > 0 && (
                <table className="w-full border-separate border-spacing-x-1 border-spacing-y-1 text-xs sm:w-auto">
                    <thead>
                        <tr className="text-left text-muted">
                            <th scope="col" className="font-normal">
                                <span className="sr-only">Check</span>
                            </th>
                            <th scope="col" className="px-1 font-normal">
                                Without the code
                            </th>
                            <th scope="col" className="px-1 font-normal">
                                With it
                            </th>
                        </tr>
                    </thead>
                    <tbody>
                        {found.map((proof) => (
                            <tr key={proof.name}>
                                <th scope="row" className="max-w-40 truncate pr-1 text-left font-mono font-medium">
                                    {proof.name}
                                </th>
                                <td>
                                    <Result tone="bad">Fails</Result>
                                </td>
                                <td>
                                    {proof.with === null ? (
                                        <Result tone="waits">Not yet</Result>
                                    ) : (
                                        <Result tone={proof.with ? 'good' : 'bad'}>
                                            {proof.with ? 'Passes' : 'Fails'}
                                        </Result>
                                    )}
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            )}
        </div>
    );
}

const results = {
    bad: { box: 'bg-stop text-white', icon: 'stop' },
    good: { box: 'bg-sign text-white', icon: 'check' },
    waits: { box: 'border border-dashed border-rule bg-white text-muted', icon: 'clock' },
} satisfies Record<string, { box: string; icon: IconName }>;

function Result({ tone, children }: { tone: keyof typeof results; children: ReactNode }) {
    return (
        <span className={`flex h-7 min-w-24 items-center gap-1.5 rounded-md px-2 font-medium ${results[tone].box}`}>
            <Icon name={results[tone].icon} className="size-3.5" />
            {children}
        </span>
    );
}
