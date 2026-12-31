import { Form } from '@inertiajs/react';
import { type ReactNode, useEffect, useRef, useState } from 'react';

import DraftNote from '../helper/DraftNote';
import { draftSent } from '../helper/store';
import { Icon } from '../icons';
import { Logo } from '../logos';
import { Field, Step } from './fields';
import SignIn from './SignIn';
import { type IntegrationRow, type OnePress, services } from './services';
import { calledBy, canSignIn } from './ways';

interface Connecting {
    provider: string;
    organization: number;
    /** The connection it renews. Without one, it connects an account beside the others. */
    row: IntegrationRow | undefined;
    /** Whether the service is connected with other accounts. */
    beside: boolean;
    /** What the setup helper filled in. */
    drafted: { url?: string; email?: string; organization?: string } | null;
    close: () => void;
}

/** Connects one service: by allowing Tollgate there where the service has that, else with a token. */
export default function ServiceSheet({
    onePress,
    comesBackTo,
    ...connecting
}: Connecting & { onePress: OnePress | undefined; comesBackTo: string }) {
    const { provider, organization, row, beside, drafted, close } = connecting;
    const service = services[provider];
    const dialog = useRef<HTMLDialogElement>(null);
    const whose = row?.account && beside ? ` as ${row.account}` : '';
    const name = row ? calledBy(row) : (service.within ?? service.name);
    const settings = { ...row?.settings, ...drafted };
    const signsIn = canSignIn(provider, onePress, settings);
    const [pasting, setPasting] = useState(
        !signsIn || Boolean(row?.has_token && !row.settings.signed_in && !row.settings.problem),
    );
    useEffect(() => {
        const shown = dialog.current;
        shown?.showModal();
        return () => shown?.close();
    }, []);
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
            <div className="flex min-h-full flex-col">
                <header className="flex items-center gap-4 border-b border-rule bg-white p-5">
                    <Logo service={provider} name={service.name} size="size-12" />
                    <div className="min-w-0 flex-1">
                        <h2 id="service-title" className="text-lg font-semibold">
                            {row
                                ? `Connect ${name} again${whose}`
                                : beside
                                  ? `Connect another ${service.name} account`
                                  : `Connect ${name}`}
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
                {pasting ? (
                    <TokenForm {...connecting}>
                        {signsIn && (
                            <button
                                type="button"
                                onClick={() => setPasting(false)}
                                className="text-sm text-sign hover:underline"
                            >
                                Connect without a token
                            </button>
                        )}
                    </TokenForm>
                ) : (
                    <SignIn
                        provider={provider}
                        organization={organization}
                        renews={row?.id}
                        settings={settings}
                        onePress={onePress}
                        comesBackTo={comesBackTo}
                        drafted={drafted !== null}
                        byToken={() => setPasting(true)}
                    />
                )}
            </div>
        </dialog>
    );
}

/** Where to make a token, and where to paste it. */
function TokenForm({ provider, organization, row, drafted, close, children }: Connecting & { children: ReactNode }) {
    const service = services[provider];
    const settings = { ...row?.settings, ...drafted };
    const [address, setAddress] = useState(settings.url ?? '');
    // Asked once the token turned out to be another account's.
    const [other, setOther] = useState<string | null>(null);
    const everyone = service.address?.everyone ?? false;
    // An app that GitHub made has no token to change: a new one takes its place.
    const keeps = (row?.has_token ?? false) && !row?.settings.account && !row?.settings.signed_in;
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
                    : service.address.hint
            }
        />
    );
    return (
        <Form
            action="/integrations"
            method="post"
            options={{ preserveScroll: true }}
            onError={(errors) => {
                if (errors.other_account) setOther(errors.other_account);
            }}
            onSuccess={() => {
                draftSent();
                close();
            }}
            className="flex flex-1 flex-col"
        >
            {({ errors, processing }) => (
                <>
                    <div className="flex-1 space-y-6 p-5">
                        {drafted && <DraftNote next="Check it, paste the token, then press Connect." />}
                        <input type="hidden" name="organization_id" value={organization} />
                        <input type="hidden" name="provider" value={provider} />
                        {row && <input type="hidden" name="integration_id" value={row.id} />}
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
                                title={
                                    provider === 'datadog'
                                        ? 'Make two keys'
                                        : `Make a ${provider === 'own_system' ? 'key' : 'token'} there`
                                }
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
                                {(provider === 'sentry' || provider === 'bitbucket') && (
                                    <Field
                                        name="organization"
                                        label={
                                            provider === 'sentry'
                                                ? 'Your organization’s short name'
                                                : 'Your workspace’s short name'
                                        }
                                        placeholder="acme"
                                        defaultValue={settings.organization ?? ''}
                                        required
                                        autoCapitalize="none"
                                        hint={
                                            provider === 'sentry'
                                                ? 'As in Sentry’s address: acme.sentry.io.'
                                                : 'As in Bitbucket’s address: bitbucket.org/acme.'
                                        }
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
                                {other && (
                                    <label className="flex cursor-pointer items-start gap-3 rounded-xl border border-stop/50 bg-white p-4 text-sm">
                                        <input
                                            type="checkbox"
                                            name="other_account"
                                            value="true"
                                            className="mt-0.5 size-4 accent-sign"
                                        />
                                        <span>
                                            <span role="alert" className="block text-stop">
                                                {other}
                                            </span>
                                            <span className="mt-1 block">
                                                Switch {row?.account ?? 'this connection'} to it, with every project
                                                that uses it.
                                            </span>
                                        </span>
                                    </label>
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
                            {processing ? `Asking ${service.within ?? service.name}…` : 'Connect'}
                        </button>
                        <p className="flex min-w-0 flex-1 basis-48 items-center gap-2 text-xs text-muted">
                            <Icon name="lock" className="size-4 shrink-0" />
                            Encrypted, and never shown again.
                        </p>
                        {children}
                    </footer>
                </>
            )}
        </Form>
    );
}
