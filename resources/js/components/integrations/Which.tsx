import { Form } from '@inertiajs/react';

import { Logo } from '../logos';
import { isCodeHost } from './accounts';
import { type Question, services } from './services';

const CHOICE = '/integrations/sign-in/choice';

/** Asks which of the places a sign-in reaches Tollgate may use, such as one of two organizations. */
export default function Which({ question }: { question: Question }) {
    const { provider, choices, missing, in_use } = question;
    const { name: service, signIn } = services[provider];
    const beside = isCodeHost(provider) && in_use.length > 0;
    return (
        <section aria-labelledby="which" className="rounded-2xl border border-rule bg-white p-5 shadow-sm sm:p-6">
            <div className="flex flex-wrap items-center gap-4">
                <Logo service={provider} name={service} size="size-14" />
                <div className="min-w-0 flex-1 basis-56">
                    <h3 id="which" className="text-lg font-semibold">
                        Which {service} {signIn?.several?.one}?
                    </h3>
                    <p className="mt-0.5 max-w-2xl text-sm text-muted">
                        {missing ? (
                            <>
                                This sign-in doesn’t reach{' '}
                                <span className="font-medium break-all text-ink">{missing}</span>. For that one, cancel,
                                connect again and {signIn?.several?.another}. Nothing changes until you press one here.
                            </>
                        ) : beside ? (
                            `You have ${choices.length}. Press the one to add. What is connected already stays connected.`
                        ) : (
                            `You have ${choices.length}. Tollgate uses only the one you press.`
                        )}
                    </p>
                </div>
            </div>
            <Form action={CHOICE} method="post">
                {({ processing }) => (
                    <ul className="mt-5 grid gap-2.5 sm:grid-cols-2">
                        {choices.map(({ id, name }) => {
                            const address = id.replace('https://', '');
                            const used = in_use.includes(id);
                            return (
                                <li key={id}>
                                    <button
                                        type="submit"
                                        name="choice"
                                        value={id}
                                        disabled={processing}
                                        className="flex h-full w-full items-center justify-between gap-3 rounded-xl border border-rule bg-white px-4 py-3 text-left hover:border-sign hover:bg-tint/60 disabled:opacity-60"
                                    >
                                        <span className="min-w-0 flex-1">
                                            <span className="block font-medium break-words">{name}</span>
                                            {address !== name && (
                                                <span className="block text-xs break-all text-muted">{address}</span>
                                            )}
                                            {used && (
                                                <span className="block text-xs font-medium text-sign">In use now</span>
                                            )}
                                        </span>
                                        <span className="text-sm font-medium text-sign">
                                            {used ? 'Keep' : 'Connect'}
                                        </span>
                                    </button>
                                </li>
                            );
                        })}
                    </ul>
                )}
            </Form>
            <Form action={CHOICE} method="delete" options={{ preserveScroll: true }} className="mt-5">
                <button type="submit" className="text-sm text-muted hover:text-sign hover:underline">
                    Cancel
                </button>
            </Form>
        </section>
    );
}
