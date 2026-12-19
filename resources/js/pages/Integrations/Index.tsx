import { Form } from '@inertiajs/react';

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

export default function Index({
    organizations,
    integrations,
}: {
    organizations: Organization[];
    integrations: IntegrationRow[];
}) {
    return (
        <Layout title="Integrations">
            <h1 className="mb-2 text-2xl font-semibold">Integrations</h1>
            <p className="mb-6 max-w-2xl text-sm text-muted">
                Tokens are encrypted at rest and never shown again, here or through the API.
            </p>
            <ul className="mb-8 rounded-lg border border-rule bg-white text-sm">
                {integrations.map((integration) => (
                    <li
                        key={integration.id}
                        className="flex justify-between border-b border-rule px-4 py-2 last:border-0"
                    >
                        <span className="font-medium">{integration.provider}</span>
                        <span className="text-muted">
                            {integration.settings.url ?? 'default URL'} ·{' '}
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
                            <select
                                id="organization_id"
                                name="organization_id"
                                className="mb-3 w-full rounded border border-rule px-3 py-2"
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
                                className="mb-3 w-full rounded border border-rule px-3 py-2"
                            >
                                <option value="github">GitHub</option>
                                <option value="gitlab">GitLab</option>
                                <option value="azure_devops">Azure DevOps</option>
                                <option value="bitbucket">Bitbucket Cloud</option>
                                <option value="jira">Jira</option>
                                <option value="linear">Linear</option>
                                <option value="sentry">Sentry (read-only, for proposals)</option>
                            </select>
                            <label className="mb-1 block text-sm" htmlFor="url">
                                URL (for self-hosted, or your Azure DevOps organization)
                            </label>
                            <input
                                id="url"
                                name="url"
                                placeholder="https://github.example.com"
                                className="mb-3 w-full rounded border border-rule px-3 py-2"
                            />
                            <label className="mb-1 block text-sm" htmlFor="api_url">
                                API URL (only if not at the usual path)
                            </label>
                            <input
                                id="api_url"
                                name="api_url"
                                className="mb-3 w-full rounded border border-rule px-3 py-2"
                            />
                            <div className="mb-3 grid grid-cols-2 gap-3">
                                <div>
                                    <label className="mb-1 block text-sm" htmlFor="app_id">
                                        GitHub App ID
                                    </label>
                                    <input
                                        id="app_id"
                                        name="app_id"
                                        className="w-full rounded border border-rule px-3 py-2"
                                    />
                                </div>
                                <div>
                                    <label className="mb-1 block text-sm" htmlFor="installation_id">
                                        Installation ID
                                    </label>
                                    <input
                                        id="installation_id"
                                        name="installation_id"
                                        className="w-full rounded border border-rule px-3 py-2"
                                    />
                                </div>
                            </div>
                            <label className="mb-1 block text-sm" htmlFor="organization">
                                Organization slug (Sentry only)
                            </label>
                            <input
                                id="organization"
                                name="organization"
                                placeholder="acme"
                                className="mb-3 w-full rounded border border-rule px-3 py-2 font-mono"
                            />
                            <label className="mb-1 block text-sm" htmlFor="email">
                                Email (Jira Cloud only)
                            </label>
                            <input
                                id="email"
                                name="email"
                                type="email"
                                className="mb-3 w-full rounded border border-rule px-3 py-2"
                            />
                            <label className="mb-1 block text-sm" htmlFor="token">
                                Token, or a GitHub App&apos;s private key
                            </label>
                            <input
                                id="token"
                                name="token"
                                type="password"
                                autoComplete="off"
                                className="mb-1 w-full rounded border border-rule px-3 py-2"
                            />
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
