import { Link, router } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import { Icon } from '../icons';
import { Logo } from '../logos';
import { arrive, leftFrom } from '../task/comingBack';
import { calledBy } from './ways';
import { type IntegrationRow, services } from './services';
import { stateOf } from './state';

/** Takes someone back to what they were writing, once the service they left it for is connected. */
export function GoesBack({ rows }: { rows: IntegrationRow[] }) {
    const [left, setLeft] = useState(() => leftFrom());
    const row = rows.find(({ provider }) => provider === left?.provider);
    const isReady = stateOf(row) === 'on';
    const path = left?.path;
    useEffect(() => {
        if (!isReady || !path) return;
        // Only once, so that they can come here again.
        arrive();
        router.visit(path, { replace: true });
    }, [isReady, path]);
    if (!left) return null;
    const name = row ? calledBy(row) : services[left.provider].name;
    return (
        <div
            role="status"
            className="mb-6 flex flex-wrap items-center gap-x-3 gap-y-2 rounded-xl border border-sign/30 bg-tint px-4 py-3 text-sm"
        >
            <Logo service={left.provider} name="" bare size="size-5" />
            <p className="min-w-0 flex-1 basis-64">
                {isReady ? `${name} is connected.` : `Once ${name} is connected, you go back to ${left.to}.`}
            </p>
            <Link href={left.path} className="flex min-h-10 items-center gap-1.5 font-medium text-sign hover:underline">
                Back to {left.to}
                <Icon name="arrow" className="size-4" />
            </Link>
            {!isReady && (
                <button
                    type="button"
                    onClick={() => {
                        arrive();
                        setLeft(null);
                    }}
                    className="min-h-10 px-2 text-muted hover:text-ink hover:underline"
                >
                    Stay here
                </button>
            )}
        </div>
    );
}
