import { router } from '@inertiajs/react';

import { Icon } from '../icons';

/** The app at Microsoft that is to let people in, once someone else agrees. */
export interface AskedFor {
    id: number;
    domain: string;
    /** The company's own ID at Microsoft. */
    company: string;
    app_id: string;
    /** The app that lets people in until then. */
    instead_of: string | null;
    /** Whether someone in charge signed in with it. */
    tried: boolean;
    asked_by: string | null;
    yours: boolean;
    may_approve: boolean;
    /** Which app they read about. */
    stamp: string;
}

/** Microsoft's own list of a company's apps, by the short address its guides use. */
export const APPS = 'https://go.microsoft.com/fwlink/?linkid=2083908';

/** What a second person reads before they say yes or no. */
export default function AskedApp({ asked }: { asked: AskedFor }) {
    const { id, may_approve: may, yours } = asked;
    return (
        <div className={`rounded-xl border bg-white p-4 text-sm shadow-sm ${may ? 'border-amber' : 'border-rule'}`}>
            <div className="flex flex-wrap items-start gap-3">
                <span className="flex size-9 shrink-0 items-center justify-center rounded-full bg-amber/25 text-ink">
                    <Icon name="key" />
                </span>
                <div className="min-w-0 flex-1 basis-56">
                    <p className="font-medium">
                        {asked.instead_of ? 'Another app for signing in with Microsoft' : 'Signing in with Microsoft'}
                    </p>
                    <p className="text-muted">
                        {yours
                            ? 'You asked and it works. Someone else who approves rules has to agree.'
                            : `${asked.asked_by ?? 'Someone'} asks, and it works. ${may ? 'You can agree to it.' : 'Someone else who approves rules has to agree.'}`}
                    </p>
                </div>
                <div className="flex flex-wrap gap-2">
                    {may && (
                        <button
                            type="button"
                            onClick={() => router.post(`/microsoft/${id}/approval`, { stamp: asked.stamp })}
                            className="flex min-h-9 items-center gap-1.5 rounded-lg bg-sign px-3.5 font-medium text-white hover:bg-sign-deep"
                        >
                            <Icon name="check" />
                            Agree
                        </button>
                    )}
                    <TakeBack asked={asked} />
                </div>
            </div>
            <dl className="mt-3 grid grid-cols-1 gap-x-6 gap-y-2 border-t border-rule pt-3 sm:grid-cols-2">
                <Fact name="Company" value={asked.domain} />
                <Fact name="Application (client) ID" value={asked.app_id} mono />
                {asked.instead_of && <Fact name="Until then" value={asked.instead_of} mono />}
            </dl>
            {may && (
                <div className="mt-3 rounded-lg bg-paper px-3.5 py-3">
                    <p>
                        Everyone who signs in with Microsoft trusts this app. Whoever owns it there could sign in as any
                        of them, you included. So look before you agree:
                    </p>
                    <ol className="mt-2 list-decimal space-y-1 pl-5">
                        <li>
                            Open{' '}
                            <a href={APPS} target="_blank" rel="noreferrer" className="text-sign hover:underline">
                                App registrations at Microsoft
                            </a>{' '}
                            and find this ID.
                        </li>
                        <li>
                            Open Owners. Best is someone who looks after your Microsoft and approves nothing in
                            Tollgate.
                        </li>
                    </ol>
                </div>
            )}
        </div>
    );
}

export function TakeBack({ asked }: { asked: AskedFor }) {
    return (
        <button
            type="button"
            onClick={() => router.delete(`/microsoft/${asked.id}/approval`, { preserveScroll: true })}
            className="min-h-9 rounded-lg border border-rule bg-white px-3.5 text-sm font-medium hover:border-stop hover:text-stop"
        >
            {asked.yours || !asked.tried ? 'Take it back' : 'Turn it down'}
        </button>
    );
}

function Fact({ name, value, mono = false }: { name: string; value: string; mono?: boolean }) {
    return (
        <div className="min-w-0">
            <dt className="text-xs text-muted">{name}</dt>
            <dd className={`break-all ${mono ? 'font-mono text-xs leading-5' : ''}`}>{value}</dd>
        </div>
    );
}
