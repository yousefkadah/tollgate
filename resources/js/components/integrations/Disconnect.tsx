import { router } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';

import { Icon } from '../icons';
import { Logo, TollgateLogo } from '../logos';
import { ProjectName } from '../projects/Mark';
import { type IntegrationRow, services } from './services';
import { isTracker, losses } from './state';
import { calledBy } from './ways';

/** Forgets a connection, once the person saw what stops without it. */
export default function Disconnect({ row, beside }: { row: IntegrationRow; beside: boolean }) {
    const [asking, setAsking] = useState(false);
    const name = nameOf(row, beside);
    return (
        <>
            <button
                type="button"
                onClick={() => setAsking(true)}
                className="inline-flex items-center gap-2 rounded-lg border border-stop/50 bg-white px-4 py-2 text-sm font-medium text-stop hover:border-stop hover:bg-stop hover:text-white"
            >
                <Icon name="unplug" />
                Disconnect
                <span className="sr-only"> {name}</span>
            </button>
            {asking && <Sure row={row} beside={beside} close={() => setAsking(false)} />}
        </>
    );
}

/** The service, and whose account it is where others are connected `beside` it. */
const nameOf = (row: IntegrationRow, beside: boolean) =>
    beside && row.account ? `${row.account} on ${calledBy(row)}` : calledBy(row);

function Sure({ row, beside, close }: { row: IntegrationRow; beside: boolean; close: () => void }) {
    const service = calledBy(row);
    const name = nameOf(row, beside);
    const dialog = useRef<HTMLDialogElement>(null);
    const stops = losses(service, row.uses, isTracker(row.provider), services[row.provider].readOnly);
    useEffect(() => {
        const shown = dialog.current;
        shown?.showModal();
        return () => shown?.close();
    }, []);
    return (
        <dialog
            ref={dialog}
            aria-labelledby="disconnect-title"
            onClose={close}
            onClick={(event) => {
                if (event.target === dialog.current) dialog.current.close();
            }}
            className="m-auto w-[calc(100%-2rem)] max-w-lg rounded-2xl bg-white p-0 text-ink shadow-2xl backdrop:bg-ink/40"
        >
            <div className="p-6">
                <div aria-hidden="true" className="mb-5 flex items-center justify-center gap-3 rounded-xl bg-paper p-5">
                    <TollgateLogo size="size-12" />
                    <span className="w-10 border-t-2 border-dashed border-stop/60 sm:w-16" />
                    <span className="grid size-9 place-items-center rounded-full bg-stop text-white">
                        <Icon name="unplug" />
                    </span>
                    <span className="w-10 border-t-2 border-dashed border-stop/60 sm:w-16" />
                    <Logo service={row.provider} name={service} size="size-12" />
                </div>
                <h2 id="disconnect-title" className="text-lg font-semibold">
                    Disconnect {name}?
                </h2>
                <h3 className="mt-4 text-sm font-medium">What stops</h3>
                {stops.length > 0 ? (
                    <ul className="mt-2 space-y-3 text-sm">
                        {stops.map(({ ids, says }) => (
                            <li key={says} className="flex gap-2.5">
                                <Icon name="stop" className="mt-0.5 size-4 text-stop" />
                                <div className="min-w-0">
                                    {says}
                                    {ids.length > 0 && (
                                        <span className="mt-1 flex flex-wrap gap-x-4 gap-y-1">
                                            {ids.map((id) => (
                                                <ProjectName key={id} id={id} />
                                            ))}
                                        </span>
                                    )}
                                </div>
                            </li>
                        ))}
                    </ul>
                ) : (
                    <p className="mt-2 text-sm text-muted">Nothing. No project uses it.</p>
                )}
                <h3 className="mt-4 text-sm font-medium">What stays</h3>
                <p className="mt-2 flex gap-2.5 text-sm">
                    <Icon name="check" className="mt-0.5 size-4 text-sign" />
                    <span>
                        Your projects, runs and rules here, and everything on {service}. Tollgate deletes only its key,
                        and you can connect again at any time.
                        {beside && ' The other accounts stay connected.'}
                    </span>
                </p>
                {(row.settings.manage_url || row.settings.signed_in) && (
                    <p className="mt-3 text-xs text-muted">
                        {service} keeps listing Tollgate as allowed until you{' '}
                        {row.settings.manage_url ? (
                            <a
                                href={row.settings.manage_url}
                                target="_blank"
                                rel="noreferrer"
                                className="text-sign hover:underline"
                            >
                                remove it there
                            </a>
                        ) : (
                            'remove it there'
                        )}
                        .
                    </p>
                )}
            </div>
            <div className="flex flex-col-reverse gap-3 border-t border-rule bg-paper p-5 sm:flex-row sm:justify-end">
                <button
                    type="button"
                    autoFocus
                    onClick={() => dialog.current?.close()}
                    className="rounded-lg border border-rule bg-white px-5 py-2.5 text-sm font-medium hover:border-sign hover:text-sign"
                >
                    Keep it connected
                </button>
                <button
                    type="button"
                    onClick={() => router.delete(`/integrations/${row.id}`, { preserveScroll: true, onFinish: close })}
                    className="inline-flex items-center justify-center gap-2 rounded-lg bg-stop px-5 py-2.5 text-sm font-medium text-white hover:bg-stop/90"
                >
                    <Icon name="unplug" />
                    Disconnect {name}
                </button>
            </div>
        </dialog>
    );
}
