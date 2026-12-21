import { Form } from '@inertiajs/react';
import { type InputHTMLAttributes, useEffect, useRef, useState } from 'react';

import Layout from '../../components/Layout';
import DraftNote from '../../components/helper/DraftNote';
import { draftSent, useDraft } from '../../components/helper/store';
import { Icon } from '../../components/icons';
import { Logo } from '../../components/logos';
import { Dot } from '../../components/overview';

interface Organization {
    id: number;
    name: string;
}

interface IntegrationRow {
    id: number;
    organization_id: number;
    provider: string;
    settings: {
        url?: string | null;
        api_url?: string | null;
        email?: string | null;
        app_id?: string | null;
        installation_id?: string | null;
        organization?: string | null;
    };
    has_token: boolean;
}

interface ProviderForm {
    label: string;
    /** The provider's name on its tile. */
    name: string;
    /** What Tollgate uses it for, on its tile. */
    purpose: string;
    /** The address field's label, or null when the provider has one address. */
    url: string | null;
    placeholder?: string;
    token: string;
    apiUrl?: boolean;
}

const providers: Record<string, ProviderForm> = {
    github: {
        label: 'GitHub',
        name: 'GitHub',
        purpose: 'Repositories, tickets and draft pull requests',
        url: 'Server address (GitHub Enterprise only)',
        placeholder: 'https://github.example.com',
        token: 'Token, or a GitHub App’s private key',
        apiUrl: true,
    },
    gitlab: {
        label: 'GitLab',
        name: 'GitLab',
        purpose: 'Repositories, tickets and draft merge requests',
        url: 'Server address (self-managed only)',
        placeholder: 'https://gitlab.example.com',
        token: 'Access token',
        apiUrl: true,
    },
    azure_devops: {
        label: 'Azure DevOps',
        name: 'Azure DevOps',
        purpose: 'Repositories and draft pull requests',
        url: 'Your organization’s address',
        placeholder: 'https://dev.azure.com/contoso',
        token: 'Personal access token',
    },
    bitbucket: {
        label: 'Bitbucket Cloud',
        name: 'Bitbucket Cloud',
        purpose: 'Repositories and draft pull requests',
        url: null,
        token: 'API token or access token',
    },
    jira: {
        label: 'Jira',
        name: 'Jira',
        purpose: 'Issues, on Jira Cloud or your own server',
        url: 'Site address',
        placeholder: 'https://acme.atlassian.net',
        token: 'API token',
    },
    linear: {
        label: 'Linear',
        name: 'Linear',
        purpose: 'Issues from your Linear workspace',
        url: null,
        token: 'API key',
    },
    sentry: {
        label: 'Sentry (read-only, for proposals)',
        name: 'Sentry',
        purpose: 'Resolved errors propose regression tests',
        url: 'Server address (self-hosted only)',
        placeholder: 'https://sentry.io',
        token: 'Auth token (read-only)',
    },
    pagerduty: {
        label: 'PagerDuty (read-only, for proposals)',
        name: 'PagerDuty',
        purpose: 'Incidents propose alerts and runbooks',
        url: 'API address (only if not api.pagerduty.com)',
        placeholder: 'https://api.pagerduty.com',
        token: 'REST API key (read-only)',
    },
    datadog: {
        label: 'Datadog (read-only, for proposals)',
        name: 'Datadog',
        purpose: 'Monitors that fired propose runbooks',
        url: 'The Datadog site you sign in to',
        placeholder: 'https://app.datadoghq.com',
        token: 'API key',
    },
};

const inputClass = 'w-full rounded border border-rule px-3 py-2';

/**
 * GitHub's own form for a fine-grained token, with what Tollgate needs filled in: reading a
 * repository, writing the approved files, the draft pull request, its status and its issues.
 */
const GITHUB_TOKEN_FORM = `https://github.com/settings/personal-access-tokens/new?${new URLSearchParams({
    name: 'Tollgate',
    description: 'Lets Tollgate read a repository and open draft pull requests',
    contents: 'write',
    pull_requests: 'write',
    statuses: 'write',
    issues: 'write',
})}`;

const families: { label: string; note: string; providers: string[] }[] = [
    {
        label: 'Code hosts',
        note: 'Where runs start from and approved changes are delivered',
        providers: ['github', 'gitlab', 'azure_devops', 'bitbucket'],
    },
    { label: 'Trackers', note: 'Tickets a run can start from', providers: ['jira', 'linear'] },
    { label: 'Production signals', note: 'Read-only, for proposals', providers: ['sentry', 'pagerduty', 'datadog'] },
];

function TextField({
    name,
    label,
    hint,
    ...input
}: { name: string; label: string; hint?: string } & InputHTMLAttributes<HTMLInputElement>) {
    return (
        <div className="mb-3">
            <label className="mb-1 block text-sm" htmlFor={name}>
                {label}
            </label>
            <input id={name} name={name} className={inputClass} {...input} />
            {hint && <p className="mt-1 text-xs text-muted">{hint}</p>}
        </div>
    );
}

function Addresses({ form, settings }: { form: ProviderForm; settings: IntegrationRow['settings'] }) {
    return (
        <>
            {form.url && (
                <TextField
                    name="url"
                    label={form.url}
                    placeholder={form.placeholder}
                    defaultValue={settings.url ?? ''}
                    hint={
                        form.name === 'Datadog'
                            ? 'Such as https://app.datadoghq.eu or https://us3.datadoghq.com. Tollgate reads its API.'
                            : undefined
                    }
                />
            )}
            {form.apiUrl && (
                <TextField
                    name="api_url"
                    label="API address (only if not at the usual path)"
                    defaultValue={settings.api_url ?? ''}
                />
            )}
        </>
    );
}

/** The two things it takes to connect GitHub, for someone who has never made a token. */
function MakeGitHubToken() {
    return (
        <ol className="mb-4 space-y-3 rounded-lg bg-paper p-4 text-sm">
            <li className="flex gap-3">
                <Step number={1} />
                <div>
                    <p className="font-medium">Make a token on GitHub</p>
                    <p className="mt-0.5 text-xs text-muted">
                        The permissions are filled in. Under Repository access, pick the repositories Tollgate may use.
                    </p>
                    <a
                        href={GITHUB_TOKEN_FORM}
                        target="_blank"
                        rel="noreferrer"
                        className="mt-2 inline-flex items-center gap-2 rounded-lg border border-rule bg-white px-3 py-1.5 text-sm hover:border-sign"
                    >
                        <Logo service="github" name="GitHub" size="size-7" />
                        Open GitHub’s form
                    </a>
                </div>
            </li>
            <li className="flex gap-3">
                <Step number={2} />
                <div>
                    <p className="font-medium">Paste it below and save</p>
                    <p className="mt-0.5 text-xs text-muted">
                        GitHub shows it once. It starts with <code className="font-mono">github_pat_</code>.
                    </p>
                </div>
            </li>
        </ol>
    );
}

function Step({ number }: { number: number }) {
    return (
        <span className="grid size-6 shrink-0 place-items-center rounded-full bg-sign text-xs font-semibold text-white">
            {number}
        </span>
    );
}

export default function Index({
    organizations,
    integrations,
}: {
    organizations: Organization[];
    integrations: IntegrationRow[];
}) {
    const draft = useDraft('integration');
    const [provider, setProvider] = useState(draft?.fields.provider ?? 'github');
    const [organization, setOrganization] = useState(draft?.organization_id ?? organizations[0]?.id);
    const chosen = providers[provider];
    const form = useRef<HTMLDivElement>(null);
    const connected = (key: string) => integrations.filter((integration) => integration.provider === key);
    // Saving replaces these, so the form starts from what is stored.
    const stored = integrations.find((row) => row.provider === provider && row.organization_id === organization);
    const drafted = draft?.fields.provider === provider ? draft.fields : null;
    const settings = { ...stored?.settings, ...drafted };
    const from = `${provider}-${organization}-${stored?.id ?? 'new'}-${drafted ? 'drafted' : ''}`;
    const organizationName = (id: number) => organizations.find((organization) => organization.id === id)?.name;
    useEffect(() => {
        if (draft) form.current?.querySelector<HTMLInputElement>('input[name="token"]')?.focus({ preventScroll: true });
    }, [draft]);
    const choose = (key: string) => {
        setProvider(key);
        form.current?.scrollIntoView({ behavior: 'smooth', block: 'start' });
        window.setTimeout(() => form.current?.querySelector<HTMLInputElement>('input[name="token"]')?.focus(), 300);
    };
    return (
        <Layout title="Integrations">
            <h1 className="mb-2 text-2xl font-semibold">Integrations</h1>
            <p className="mb-6 max-w-2xl text-sm text-muted">
                Tokens and keys are encrypted at rest and never shown again, here or through the API.
            </p>
            <div className="mb-10 space-y-6">
                {families.map((family) => (
                    <section key={family.label} aria-label={family.label}>
                        <div className="mb-2 flex flex-wrap items-baseline gap-x-3">
                            <h2 className="font-semibold">{family.label}</h2>
                            <p className="text-xs text-muted">{family.note}</p>
                        </div>
                        <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                            {family.providers.map((key) => {
                                const rows = connected(key);
                                const on = rows.length > 0;
                                const missingToken = rows.some((row) => !row.has_token);
                                return (
                                    <li
                                        key={key}
                                        className={`flex flex-col rounded-xl border bg-white p-4 shadow-sm ${
                                            on ? 'border-good ring-1 ring-good/50' : 'border-rule'
                                        }`}
                                    >
                                        <div className="flex items-center gap-3">
                                            <Logo service={key} name={providers[key].name} size="size-10" />
                                            <div className="min-w-0">
                                                <p className="font-medium">{providers[key].name}</p>
                                                <span
                                                    className={`mt-0.5 flex items-center gap-1.5 text-xs ${
                                                        on ? (missingToken ? 'text-stop' : 'text-sign') : 'text-muted'
                                                    }`}
                                                >
                                                    {on ? (
                                                        <Icon
                                                            name={missingToken ? 'warning' : 'connected'}
                                                            className="size-3.5"
                                                        />
                                                    ) : (
                                                        <Dot color="bg-rule" size="size-2" />
                                                    )}
                                                    {on ? (missingToken ? 'No token' : 'Connected') : 'Not connected'}
                                                </span>
                                            </div>
                                        </div>
                                        <p className="mt-2 text-xs text-muted">{providers[key].purpose}</p>
                                        {rows
                                            .filter((row) => organizations.length > 1 || row.settings.url)
                                            .map((row) => (
                                                <p key={row.id} className="mt-2 truncate text-xs">
                                                    {organizations.length > 1 && (
                                                        <span className="font-medium">
                                                            {organizationName(row.organization_id) ?? 'Organization'}
                                                            {row.settings.url && ' · '}
                                                        </span>
                                                    )}
                                                    <span className="text-muted">{row.settings.url}</span>
                                                </p>
                                            ))}
                                        {organizations.length > 0 && (
                                            <div className="mt-auto pt-3">
                                                <button
                                                    type="button"
                                                    onClick={() => choose(key)}
                                                    className={`rounded-md px-3 py-1 text-sm ${
                                                        on
                                                            ? 'border border-rule hover:bg-paper'
                                                            : 'bg-sign text-white hover:bg-sign-deep'
                                                    }`}
                                                >
                                                    {on ? 'Update' : 'Connect'}
                                                    <span className="sr-only"> {providers[key].name}</span>
                                                </button>
                                            </div>
                                        )}
                                    </li>
                                );
                            })}
                        </ul>
                    </section>
                ))}
            </div>
            {organizations.length > 0 && (
                <div ref={form} className="scroll-mt-6">
                    {drafted && <DraftNote next="Check it, paste the token, then press Save." />}
                    <Form
                        action="/integrations"
                        method="post"
                        resetOnSuccess
                        onSuccess={draftSent}
                        className="max-w-lg rounded-xl border border-rule bg-white p-5 shadow-sm"
                    >
                        {({ errors, processing }) => (
                            <>
                                <h2 className="mb-4 font-semibold">Connect or update</h2>
                                <label className="mb-1 block text-sm" htmlFor="organization_id">
                                    Organization
                                </label>
                                <select
                                    id="organization_id"
                                    name="organization_id"
                                    value={organization}
                                    onChange={(event) => setOrganization(Number(event.target.value))}
                                    className={`mb-3 ${inputClass}`}
                                >
                                    {organizations.map((organization) => (
                                        <option key={organization.id} value={organization.id}>
                                            {organization.name}
                                        </option>
                                    ))}
                                </select>
                                <label className="mb-1 block text-sm" htmlFor="provider">
                                    Provider
                                </label>
                                <select
                                    id="provider"
                                    name="provider"
                                    value={provider}
                                    onChange={(event) => setProvider(event.target.value)}
                                    className={`mb-3 ${inputClass}`}
                                >
                                    {Object.entries(providers).map(([value, form]) => (
                                        <option key={value} value={value}>
                                            {form.label}
                                        </option>
                                    ))}
                                </select>
                                {provider === 'github' && <MakeGitHubToken />}
                                {provider !== 'github' && <Addresses key={from} form={chosen} settings={settings} />}
                                {provider === 'sentry' && (
                                    <TextField
                                        name="organization"
                                        label="Organization slug"
                                        placeholder="acme"
                                        key={from}
                                        defaultValue={settings.organization ?? ''}
                                        className={`${inputClass} font-mono`}
                                    />
                                )}
                                {provider === 'jira' && (
                                    <TextField
                                        name="email"
                                        label="Email (Jira Cloud only)"
                                        key={from}
                                        defaultValue={settings.email ?? ''}
                                        type="email"
                                        autoComplete="off"
                                    />
                                )}
                                <TextField
                                    key={`${provider}-token`}
                                    name="token"
                                    label={provider === 'github' ? 'Token' : chosen.token}
                                    type="password"
                                    autoComplete="off"
                                    hint={stored?.has_token ? 'Leave empty to keep the stored one.' : undefined}
                                />
                                {provider === 'github' && (
                                    <details
                                        key={from}
                                        open={Boolean(settings.url || settings.app_id)}
                                        className="mb-3 rounded-lg border border-rule p-3"
                                    >
                                        <summary className="cursor-pointer text-sm">
                                            GitHub Enterprise, or a GitHub App
                                        </summary>
                                        <div className="mt-3">
                                            <Addresses form={chosen} settings={settings} />
                                            <div className="grid grid-cols-2 gap-3">
                                                <TextField
                                                    name="app_id"
                                                    label="GitHub App ID"
                                                    defaultValue={settings.app_id ?? ''}
                                                />
                                                <TextField
                                                    name="installation_id"
                                                    label="Installation ID"
                                                    defaultValue={settings.installation_id ?? ''}
                                                />
                                            </div>
                                            <p className="text-xs text-muted">
                                                For an app, paste its private key as the token.
                                            </p>
                                        </div>
                                    </details>
                                )}
                                {provider === 'datadog' && (
                                    <TextField
                                        name="application_key"
                                        label="Application key"
                                        type="password"
                                        autoComplete="off"
                                        hint="Scoped to monitors_read. Give it with the API key."
                                    />
                                )}
                                {Object.values(errors).map((error) => (
                                    <p key={error} className="text-sm text-stop">
                                        {error}
                                    </p>
                                ))}
                                <button
                                    type="submit"
                                    disabled={processing}
                                    className="mt-4 rounded bg-sign px-4 py-2 font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                                >
                                    Save
                                </button>
                            </>
                        )}
                    </Form>
                </div>
            )}
        </Layout>
    );
}
