import { Form } from '@inertiajs/react';

import Layout, { Section } from '../../components/Layout';
import type { ModelRoute, Organization } from '../../types';

interface Budget {
    organization_id: number;
    month: string;
    limit_cents: number | null;
    reserved_cents: number;
    spent_cents: number;
}

interface Props {
    organizations: Organization[];
    routes: { route: ModelRoute; credential_set: boolean }[];
    budgets: Budget[];
}

const dollars = (cents: number) => `$${(cents / 100).toFixed(2)}`;
const perMillion = (microDollars: number) => `$${(microDollars / 1_000_000).toFixed(2)}`;

export default function Index({ organizations, routes, budgets }: Props) {
    if (organizations.length === 0) {
        return (
            <Layout title="Models">
                <p className="rounded border border-dashed border-rule bg-white p-8 text-center text-muted">
                    Only chief engineers manage model routes and budgets.
                </p>
            </Layout>
        );
    }

    return (
        <Layout title="Models">
            <h1 className="mb-2 text-2xl font-semibold">Models</h1>
            <p className="mb-6 max-w-3xl text-sm text-muted">
                Each run uses the cheapest route its rules allow for the project&apos;s data class. Agents reach models
                only through Tollgate&apos;s gateway, with a token that works for their run alone. Provider keys stay on
                the server and are never stored in the database. The gateway refuses tools that run at the provider,
                such as web search, fetching a URL or a remote MCP server, because they would reach past the sandbox.
            </p>

            {organizations.map((organization) => {
                const budget = budgets.find((b) => b.organization_id === organization.id);
                const own = routes.filter(({ route }) => route.organization_id === organization.id);
                return (
                    <div key={organization.id} className="mb-10">
                        <Section title={`${organization.name} · ${budget?.month ?? ''}`}>
                            <div className="flex flex-wrap items-end justify-between gap-4 rounded-lg border border-rule bg-white p-4 text-sm">
                                <p>
                                    Spent <strong>{dollars(budget?.spent_cents ?? 0)}</strong>, reserved by running
                                    agents <strong>{dollars(budget?.reserved_cents ?? 0)}</strong>, of{' '}
                                    <strong>
                                        {budget?.limit_cents == null ? 'no limit' : dollars(budget.limit_cents)}
                                    </strong>{' '}
                                    this month.
                                </p>
                                <Form
                                    action={`/organizations/${organization.id}/budget`}
                                    method="put"
                                    className="flex items-end gap-2"
                                >
                                    {({ errors }) => (
                                        <>
                                            <div>
                                                <label
                                                    htmlFor={`budget-${organization.id}`}
                                                    className="mb-1 block text-xs text-muted"
                                                >
                                                    Monthly limit in dollars (empty for none)
                                                </label>
                                                <input
                                                    id={`budget-${organization.id}`}
                                                    name="monthly_dollars"
                                                    inputMode="decimal"
                                                    defaultValue={
                                                        budget?.limit_cents == null ? '' : budget.limit_cents / 100
                                                    }
                                                    className="w-36 rounded border border-rule px-3 py-1.5"
                                                />
                                                {errors.monthly_dollars && (
                                                    <p className="text-xs text-stop">{errors.monthly_dollars}</p>
                                                )}
                                            </div>
                                            <button
                                                type="submit"
                                                className="rounded border border-rule px-3 py-1.5 hover:bg-paper"
                                            >
                                                Save
                                            </button>
                                        </>
                                    )}
                                </Form>
                            </div>
                        </Section>

                        <Section title="Routes">
                            {own.length === 0 ? (
                                <p className="rounded border border-dashed border-rule bg-white p-4 text-sm text-muted">
                                    No routes, so agents run with no network at all.
                                </p>
                            ) : (
                                <table className="w-full overflow-hidden rounded-lg border border-rule bg-white text-sm">
                                    <thead className="bg-paper text-left text-xs text-muted">
                                        <tr>
                                            <th className="px-3 py-2">Name</th>
                                            <th className="px-3 py-2">Model</th>
                                            <th className="px-3 py-2">Per million tokens, in / out</th>
                                            <th className="px-3 py-2">Sees code up to</th>
                                            <th className="px-3 py-2">Key</th>
                                            <th />
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {own.map(({ route, credential_set }) => (
                                            <tr key={route.id} className="border-t border-rule">
                                                <td className="px-3 py-2 font-medium">{route.name}</td>
                                                <td className="px-3 py-2">
                                                    {route.provider} ·{' '}
                                                    <code className="font-mono text-xs">{route.model}</code>
                                                </td>
                                                <td className="px-3 py-2">
                                                    {perMillion(route.input_price)} / {perMillion(route.output_price)}
                                                </td>
                                                <td className="px-3 py-2">{route.max_data_class}</td>
                                                <td className="px-3 py-2">
                                                    <code className="font-mono text-xs">{route.credential}</code>{' '}
                                                    {credential_set ? (
                                                        <span className="text-sign">set</span>
                                                    ) : (
                                                        <span className="text-stop">not set on this server</span>
                                                    )}
                                                </td>
                                                <td className="px-3 py-2 text-right">
                                                    <Form action={`/routes/${route.id}`} method="delete">
                                                        <button
                                                            type="submit"
                                                            className="text-xs text-stop hover:underline"
                                                        >
                                                            Remove
                                                        </button>
                                                    </Form>
                                                </td>
                                            </tr>
                                        ))}
                                    </tbody>
                                </table>
                            )}
                        </Section>

                        <Section title="Add or change a route">
                            <Form
                                action="/routes"
                                method="post"
                                className="grid gap-3 rounded-lg border border-rule bg-white p-4 text-sm md:grid-cols-3"
                            >
                                {({ errors, processing }) => (
                                    <>
                                        <input type="hidden" name="organization_id" value={organization.id} />
                                        <Field
                                            id={organization.id}
                                            name="name"
                                            label="Name"
                                            placeholder="claude-eu"
                                            error={errors.name}
                                        />
                                        <div>
                                            <label
                                                htmlFor={`provider-${organization.id}`}
                                                className="mb-1 block text-xs text-muted"
                                            >
                                                API
                                            </label>
                                            <select
                                                id={`provider-${organization.id}`}
                                                name="provider"
                                                className="w-full rounded border border-rule px-3 py-1.5"
                                            >
                                                <option value="anthropic">Anthropic</option>
                                                <option value="openai">OpenAI</option>
                                                <option value="google">Google (Gemini API)</option>
                                            </select>
                                        </div>
                                        <Field id={organization.id} name="model" label="Model" error={errors.model} />
                                        <Field
                                            id={organization.id}
                                            name="base_url"
                                            label="Base URL"
                                            placeholder="https://api.anthropic.com"
                                            error={errors.base_url}
                                        />
                                        <Field
                                            id={organization.id}
                                            name="input_dollars"
                                            label="Dollars per million input tokens"
                                            error={errors.input_dollars}
                                        />
                                        <Field
                                            id={organization.id}
                                            name="output_dollars"
                                            label="Dollars per million output tokens"
                                            error={errors.output_dollars}
                                        />
                                        <div>
                                            <label
                                                htmlFor={`class-${organization.id}`}
                                                className="mb-1 block text-xs text-muted"
                                            >
                                                Most sensitive code it may see
                                            </label>
                                            <select
                                                id={`class-${organization.id}`}
                                                name="max_data_class"
                                                defaultValue="internal"
                                                className="w-full rounded border border-rule px-3 py-1.5"
                                            >
                                                <option value="public">public</option>
                                                <option value="internal">internal</option>
                                                <option value="confidential">confidential</option>
                                                <option value="restricted">restricted</option>
                                            </select>
                                        </div>
                                        <Field
                                            id={organization.id}
                                            name="credential"
                                            label="Read the key from"
                                            placeholder="env:ANTHROPIC_API_KEY"
                                            error={errors.credential}
                                        />
                                        <div className="flex items-end">
                                            <button
                                                type="submit"
                                                disabled={processing}
                                                className="rounded bg-sign px-4 py-1.5 font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                                            >
                                                Save route
                                            </button>
                                        </div>
                                    </>
                                )}
                            </Form>
                        </Section>
                    </div>
                );
            })}
        </Layout>
    );
}

function Field({
    id,
    name,
    label,
    placeholder,
    error,
}: {
    id: number;
    name: string;
    label: string;
    placeholder?: string;
    error?: string;
}) {
    const inputId = `${name}-${id}`;
    return (
        <div>
            <label htmlFor={inputId} className="mb-1 block text-xs text-muted">
                {label}
            </label>
            <input
                id={inputId}
                name={name}
                placeholder={placeholder}
                className="w-full rounded border border-rule px-3 py-1.5"
            />
            {error && <p className="text-xs text-stop">{error}</p>}
        </div>
    );
}
