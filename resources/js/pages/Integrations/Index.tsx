import { Form } from '@inertiajs/react';
import { type InputHTMLAttributes, useState } from 'react';

import Layout from '../../components/Layout';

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
    /** The address field's label, or null when the provider has one address. */
    url: string | null;
    placeholder?: string;
    token: string;
    apiUrl?: boolean;
}

const providers: Record<string, ProviderForm> = {
    github: {
        label: 'GitHub',
        url: 'Server address (GitHub Enterprise only)',
        placeholder: 'https://github.example.com',
        token: 'Token, or a GitHub App’s private key',
        apiUrl: true,
    },
    gitlab: {
        label: 'GitLab',
        url: 'Server address (self-managed only)',
        placeholder: 'https://gitlab.example.com',
        token: 'Access token',
        apiUrl: true,
    },
    azure_devops: {
        label: 'Azure DevOps',
        url: 'Your organization’s address',
        placeholder: 'https://dev.azure.com/contoso',
        token: 'Personal access token',
    },
    bitbucket: { label: 'Bitbucket Cloud', url: null, token: 'API token or access token' },
    jira: { label: 'Jira', url: 'Site address', placeholder: 'https://acme.atlassian.net', token: 'API token' },
    linear: { label: 'Linear', url: null, token: 'API key' },
    sentry: {
        label: 'Sentry (read-only, for proposals)',
        url: 'Server address (self-hosted only)',
        placeholder: 'https://sentry.io',
        token: 'Auth token (read-only)',
    },
    pagerduty: {
        label: 'PagerDuty (read-only, for proposals)',
        url: 'API address (only if not api.pagerduty.com)',
        placeholder: 'https://api.pagerduty.com',
        token: 'REST API key (read-only)',
    },
    datadog: {
        label: 'Datadog (read-only, for proposals)',
        url: 'The Datadog site you sign in to',
        placeholder: 'https://app.datadoghq.com',
        token: 'API key',
    },
};

const inputClass = 'w-full rounded border border-rule px-3 py-2';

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

export default function Index({
    organizations,
    integrations,
}: {
    organizations: Organization[];
    integrations: IntegrationRow[];
}) {
    const [provider, setProvider] = useState('github');
    const chosen = providers[provider];
    return (
        <Layout title="Integrations">
            <h1 className="mb-2 text-2xl font-semibold">Integrations</h1>
            <p className="mb-6 max-w-2xl text-sm text-muted">
                Tokens and keys are encrypted at rest and never shown again, here or through the API.
            </p>
            <ul className="mb-8 rounded-lg border border-rule bg-white text-sm">
                {integrations.map((integration) => (
                    <li
                        key={integration.id}
                        className="flex justify-between gap-4 border-b border-rule px-4 py-2 last:border-0"
                    >
                        <span className="font-medium">
                            {providers[integration.provider]?.label.replace(/ \(.*\)$/, '') ?? integration.provider}
                        </span>
                        <span className="truncate text-muted">
                            {integration.settings.url ?? 'default address'} ·{' '}
                            {integration.has_token ? 'token stored' : 'no token'}
                        </span>
                    </li>
                ))}
                {integrations.length === 0 && (
                    <li className="px-4 py-6 text-center text-muted">No integrations yet.</li>
                )}
            </ul>
            {organizations.length > 0 && (
                <Form
                    action="/integrations"
                    method="post"
                    resetOnSuccess
                    className="max-w-lg rounded-lg border border-rule bg-white p-5"
                >
                    {({ errors, processing }) => (
                        <>
                            <h2 className="mb-4 font-semibold">Connect or update</h2>
                            <label className="mb-1 block text-sm" htmlFor="organization_id">
                                Organization
                            </label>
                            <select id="organization_id" name="organization_id" className={`mb-3 ${inputClass}`}>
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
                            {chosen.url && (
                                <TextField
                                    key={`${provider}-url`}
                                    name="url"
                                    label={chosen.url}
                                    placeholder={chosen.placeholder}
                                    hint={
                                        provider === 'datadog'
                                            ? 'Such as https://app.datadoghq.eu or https://us3.datadoghq.com. Tollgate reads its API.'
                                            : undefined
                                    }
                                />
                            )}
                            {chosen.apiUrl && (
                                <TextField name="api_url" label="API address (only if not at the usual path)" />
                            )}
                            {provider === 'github' && (
                                <div className="grid grid-cols-2 gap-3">
                                    <TextField name="app_id" label="GitHub App ID" />
                                    <TextField name="installation_id" label="Installation ID" />
                                </div>
                            )}
                            {provider === 'sentry' && (
                                <TextField
                                    name="organization"
                                    label="Organization slug"
                                    placeholder="acme"
                                    className={`${inputClass} font-mono`}
                                />
                            )}
                            {provider === 'jira' && (
                                <TextField
                                    name="email"
                                    label="Email (Jira Cloud only)"
                                    type="email"
                                    autoComplete="off"
                                />
                            )}
                            <TextField
                                key={`${provider}-token`}
                                name="token"
                                label={chosen.token}
                                type="password"
                                autoComplete="off"
                                hint="Leave empty to keep the stored one."
                            />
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
            )}
        </Layout>
    );
}
