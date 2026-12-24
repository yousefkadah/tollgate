import { Form } from '@inertiajs/react';

import { Icon, type IconName } from '../icons';

export interface PutBackState {
    id: number;
    /** The Tollgate that made the backup. */
    version: string;
    made_at: string;
    can_go_on: boolean;
}

const waits: { icon: IconName; says: string }[] = [
    { icon: 'proposals', says: 'Starting work' },
    { icon: 'merged', says: 'Following pull requests' },
    { icon: 'exports', says: 'Sending records' },
    { icon: 'key', says: 'Renewing sign-ins' },
];

/** A Tollgate put back from a backup, which does nothing by itself until someone says it may. */
export function PutBack({ state }: { state: PutBackState }) {
    const made = new Date(state.made_at).toLocaleString('en-GB', {
        day: 'numeric',
        month: 'long',
        year: 'numeric',
        hour: '2-digit',
        minute: '2-digit',
    });
    return (
        <section
            aria-labelledby="put-back"
            className="mb-6 rounded-2xl border border-amber bg-white p-4 shadow-sm sm:p-5"
        >
            <div className="flex flex-wrap items-start justify-between gap-4">
                <div className="flex min-w-0 flex-1 basis-80 gap-3">
                    <span
                        className="flex size-9 shrink-0 items-center justify-center rounded-full bg-amber/25"
                        aria-hidden="true"
                    >
                        <Icon name="reverted" className="size-4.5" />
                    </span>
                    <div className="min-w-0">
                        <h2 id="put-back" className="font-semibold">
                            Put back from a backup, and waiting
                        </h2>
                        <p className="mt-1 max-w-prose text-sm text-muted">
                            The backup is from {made}. If you only try it, look around and leave it like this: the
                            Tollgate you work with isn’t disturbed. If this is the one you work with now, let it go on.
                        </p>
                    </div>
                </div>
                {state.can_go_on ? (
                    <Form action={`/restorations/${state.id}`} method="patch">
                        <button
                            type="submit"
                            className="flex items-center gap-1.5 rounded-lg bg-sign px-4 py-2 text-sm font-medium text-white shadow-sm hover:bg-sign-deep"
                        >
                            <Icon name="runs" />
                            Go on from here
                        </button>
                    </Form>
                ) : (
                    <p className="text-sm text-muted">A chief engineer lets it go on.</p>
                )}
            </div>
            <ul className="mt-4 grid grid-cols-2 gap-2 sm:grid-cols-4" aria-label="What waits">
                {waits.map(({ icon, says }) => (
                    <li
                        key={says}
                        className="flex items-center gap-2 rounded-lg border border-dashed border-rule bg-paper px-3 py-2 text-xs text-muted"
                    >
                        <Icon name={icon} className="size-4 shrink-0" />
                        <span className="min-w-0">{says}</span>
                        <Icon name="clock" className="ml-auto size-3.5 shrink-0" />
                    </li>
                ))}
            </ul>
            <p className="mt-3 text-xs text-muted">
                Afterwards, connect again what the Integrations page says has ended, and switch marked tickets on again.
            </p>
        </section>
    );
}
