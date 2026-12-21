import { Form } from '@inertiajs/react';
import { type InputHTMLAttributes, type ReactNode, useEffect, useRef, useState } from 'react';

import DraftNote from '../helper/DraftNote';
import { draftSent } from '../helper/store';
import { Icon } from '../icons';
import { Logo } from '../logos';
import { type IntegrationRow, services } from './services';

const inputClass = 'w-full rounded-lg border border-rule bg-white px-3 py-2.5 focus:border-sign';

function Field({
    name,
    label,
    hint,
    error,
    ...input
}: { name: string; label: string; hint?: string; error?: string } & InputHTMLAttributes<HTMLInputElement>) {
    return (
        <div>
            <label className="mb-1 block text-sm font-medium" htmlFor={name}>
                {label}
            </label>
            <input
                id={name}
                name={name}
                aria-invalid={error ? true : undefined}
                aria-describedby={error ? `${name}-error` : undefined}
                className={inputClass}
                {...input}
            />
            {hint && <p className="mt-1 text-xs text-muted">{hint}</p>}
            {error && (
                <p id={`${name}-error`} className="mt-1 text-sm text-stop">
                    {error}
                </p>
            )}
        </div>
    );
}

function Step({ number, title, children }: { number: number; title: string; children: ReactNode }) {
    return (
        <li className="flex gap-4">
            <span className="grid size-7 shrink-0 place-items-center rounded-full bg-sign text-xs font-semibold text-white">
                {number}
            </span>
            <div className="min-w-0 flex-1 space-y-3 pb-1">
                <h3 className="pt-0.5 font-medium">{title}</h3>
                {children}
            </div>
        </li>
    );
}

/** Connects one service with a token: where to make it, and where to paste it. */
export default function ServiceSheet({
    provider,
    organization,
    row,
    drafted,
    close,
}: {
    provider: string;
    organization: number;
    row: IntegrationRow | undefined;
    /** What the setup helper filled in. */
    drafted: { url?: string; email?: string; organization?: string } | null;
    close: () => void;
}) {
    const service = services[provider];
    const settings = { ...row?.settings, ...drafted };
    const [address, setAddress] = useState(settings.url ?? '');
    const dialog = useRef<HTMLDialogElement>(null);
    useEffect(() => {
        const shown = dialog.current;
        shown?.showModal();
        return () => shown?.close();
    }, []);
    const everyone = service.address?.everyone ?? false;
    // An app that GitHub made has no token to change: a new one takes its place.
    const keeps = (row?.has_token ?? false) && !row?.settings.account;
    const addressField = service.address && (
        <Field
            name="url"
            label={service.address.label}
            placeholder={service.address.placeholder}
            value={address}
            onChange={(event) => setAddress(event.target.value)}
            inputMode="url"
            autoComplete="off"
            required={everyone && provider !== 'datadog'}
            hint={
                provider === 'datadog'
                    ? 'Such as https://app.datadoghq.eu or https://us3.datadoghq.com. Empty means the first US site.'
                    : undefined
            }
        />
    );
    return (
        <dialog
            ref={dialog}
            aria-labelledby="service-title"
            onClose={close}
            onClick={(event) => {
                if (event.target === dialog.current) dialog.current.close();
            }}
            className="m-0 ml-auto h-dvh max-h-none w-full max-w-lg overflow-y-auto bg-paper p-0 text-ink shadow-2xl backdrop:bg-ink/40"
        >
            <Form
                action="/integrations"
                method="post"
                options={{ preserveScroll: true }}
                onSuccess={() => {
                    draftSent();
                    close();
                }}
                className="flex min-h-full flex-col"
            >
                {({ errors, processing }) => (
                    <>
                        <header className="flex items-center gap-4 border-b border-rule bg-white p-5">
                            <Logo service={provider} name={service.name} size="size-12" />
                            <div className="min-w-0 flex-1">
                                <h2 id="service-title" className="text-lg font-semibold">
                                    {row?.has_token ? `Update ${service.name}` : `Connect ${service.name}`}
                                </h2>
                                <p className="text-sm text-muted">{service.purpose}</p>
                            </div>
                            <button
                                type="button"
                                onClick={() => dialog.current?.close()}
                                className="rounded-lg p-2 text-muted hover:bg-paper hover:text-ink"
                            >
                                <Icon name="close" className="size-5" />
                                <span className="sr-only">Close</span>
                            </button>
                        </header>
                        <div className="flex-1 space-y-6 p-5">
                            {drafted && <DraftNote next="Check it, paste the token, then press Save." />}
                            <input type="hidden" name="organization_id" value={organization} />
                            <input type="hidden" name="provider" value={provider} />
                            <ol className="space-y-6">
                                {everyone && (
                                    <Step number={1} title="Where is it?">
                                        {addressField}
                                        {provider === 'jira' && (
                                            <Field
                                                name="email"
                                                label="The email you log in to Jira with"
                                                type="email"
                                                autoComplete="off"
                                                defaultValue={settings.email ?? ''}
                                                hint="Leave it empty for a Jira server of your own."
                                            />
                                        )}
                                    </Step>
                                )}
                                <Step
                                    number={everyone ? 2 : 1}
                                    title={provider === 'datadog' ? 'Make two keys' : 'Make a token there'}
                                >
                                    <p className="text-sm text-muted">{service.how}</p>
                                    <div className="flex flex-wrap gap-2">
                                        {service.make.map((page) => {
                                            const href = page.at(address);
                                            return href ? (
                                                <a
                                                    key={page.label}
                                                    href={href}
                                                    target="_blank"
                                                    rel="noreferrer"
                                                    className="inline-flex items-center gap-2 rounded-lg border border-rule bg-white px-4 py-2 text-sm font-medium shadow-sm hover:border-sign hover:text-sign"
                                                >
                                                    {page.label}
                                                    <Icon name="arrow" className="size-4" />
                                                </a>
                                            ) : (
                                                <p key={page.label} className="text-sm text-muted">
                                                    Fill in the address first, and a button for its page appears here.
                                                </p>
                                            );
                                        })}
                                    </div>
                                </Step>
                                <Step number={everyone ? 3 : 2} title="Paste it here">
                                    {provider === 'sentry' && (
                                        <Field
                                            name="organization"
                                            label="Your organization’s short name"
                                            placeholder="acme"
                                            defaultValue={settings.organization ?? ''}
                                            required
                                            autoCapitalize="none"
                                            hint="As in Sentry’s address: acme.sentry.io."
                                            error={errors.organization}
                                        />
                                    )}
                                    <Field
                                        name="token"
                                        label={service.token}
                                        type="password"
                                        autoComplete="off"
                                        required={!keeps}
                                        hint={keeps ? 'Leave it empty to keep the one you saved.' : undefined}
                                        error={errors.token}
                                    />
                                    {provider === 'datadog' && (
                                        <Field
                                            name="application_key"
                                            label="Application key"
                                            type="password"
                                            autoComplete="off"
                                            required={!keeps}
                                            error={errors.application_key}
                                        />
                                    )}
                                </Step>
                            </ol>
                            {service.address && !everyone && (
                                <details
                                    open={Boolean(settings.url || settings.api_url || errors.url)}
                                    className="rounded-xl border border-rule bg-white p-4"
                                >
                                    <summary className="cursor-pointer text-sm font-medium">
                                        {provider === 'github'
                                            ? 'GitHub Enterprise, or an app you made yourself'
                                            : provider === 'pagerduty'
                                              ? 'Your account is in the EU'
                                              : 'You run your own server'}
                                    </summary>
                                    <div className="mt-4 space-y-4">
                                        {addressField}
                                        {(provider === 'github' || provider === 'gitlab') && (
                                            <Field
                                                name="api_url"
                                                label="API address, if it isn’t at the usual path"
                                                defaultValue={settings.api_url ?? ''}
                                                autoComplete="off"
                                            />
                                        )}
                                        {provider === 'github' && (
                                            <>
                                                <div className="grid grid-cols-2 gap-3">
                                                    <Field
                                                        name="app_id"
                                                        label="App ID"
                                                        defaultValue={keeps ? (settings.app_id ?? '') : ''}
                                                    />
                                                    <Field
                                                        name="installation_id"
                                                        label="Installation ID"
                                                        defaultValue={keeps ? (settings.installation_id ?? '') : ''}
                                                    />
                                                </div>
                                                <p className="text-xs text-muted">
                                                    For an app, paste its private key as the token.
                                                </p>
                                            </>
                                        )}
                                    </div>
                                </details>
                            )}
                            {errors.url && (
                                <p role="alert" className="text-sm text-stop">
                                    {errors.url}
                                </p>
                            )}
                        </div>
                        <footer className="sticky bottom-0 flex flex-wrap items-center gap-4 border-t border-rule bg-white p-5">
                            <button
                                type="submit"
                                disabled={processing}
                                className="rounded-lg bg-sign px-6 py-2.5 font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                            >
                                {processing ? 'Saving…' : 'Save'}
                            </button>
                            <p className="flex min-w-0 flex-1 basis-48 items-center gap-2 text-xs text-muted">
                                <Icon name="lock" className="size-4 shrink-0" />
                                Encrypted, and never shown again.
                            </p>
                        </footer>
                    </>
                )}
            </Form>
        </dialog>
    );
}
