import { router } from '@inertiajs/react';
import { useState } from 'react';

import { Logo } from '../logos';
import { type Question, services } from './services';

/** Asks which of the places a sign-in reaches Tollgate may use, such as one of two organizations. */
export default function Which({ question }: { question: Question }) {
    const { provider, choices, missing } = question;
    const { name: service, signIn } = services[provider];
    const [busy, setBusy] = useState(false);
    const sent = { preserveScroll: true, onStart: () => setBusy(true), onFinish: () => setBusy(false) };
    return (
        <section aria-labelledby="which" className="rounded-2xl border border-rule bg-white p-5 shadow-sm sm:p-6">
            <div className="flex flex-wrap items-center gap-4">
                <Logo service={provider} name={service} size="size-14" />
                <div className="min-w-0 flex-1 basis-56">
                    <h3 id="which" className="text-lg font-semibold">
                        Which {service} {signIn?.several}?
                    </h3>
                    <p className="mt-0.5 text-sm text-muted">
                        {missing ? (
                            <>
                                This sign-in doesn’t reach <span className="break-all">{missing}</span>. Press another,
                                or cancel and log in there with the account that does.
                            </>
                        ) : (
                            `You have ${choices.length}. Tollgate uses only the one you press.`
                        )}
                    </p>
                </div>
            </div>
            <ul className="mt-5 grid gap-2.5 sm:grid-cols-2">
                {choices.map(({ id, name }) => {
                    const address = id.replace('https://', '');
                    return (
                        <li key={id}>
                            <button
                                type="button"
                                disabled={busy}
                                onClick={() => router.post('/integrations/sign-in/choice', { choice: id }, sent)}
                                className="flex h-full w-full items-center justify-between gap-3 rounded-xl border border-rule bg-white px-4 py-3 text-left hover:border-sign hover:bg-tint/60 disabled:opacity-60"
                            >
                                <span className="min-w-0 flex-1">
                                    <span className="block font-medium break-words">{name}</span>
                                    {address !== name && (
                                        <span className="block text-xs break-all text-muted">{address}</span>
                                    )}
                                </span>
                                <span className="text-sm font-medium text-sign">Connect</span>
                            </button>
                        </li>
                    );
                })}
            </ul>
            <button
                type="button"
                disabled={busy}
                onClick={() => router.delete('/integrations/sign-in', sent)}
                className="mt-5 text-sm text-muted hover:text-sign hover:underline"
            >
                Cancel
            </button>
        </section>
    );
}
