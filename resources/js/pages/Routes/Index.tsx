import { Form, Link } from '@inertiajs/react';

import Layout, { Section } from '../../components/Layout';
import DraftNote from '../../components/helper/DraftNote';
import { draftSent, useDraft } from '../../components/helper/store';
import { Icon } from '../../components/icons';
import { Logo } from '../../components/logos';
import { OWN_PLAN, tokens } from '../../components/tokens';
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

/** Spent in royal blue, reserved in light blue: the darker one is money already gone. */
const SPENT = 'bg-sign';
const RESERVED = 'bg-good';

/** This month's spend and reservations against the limit, as one bar. */
function BudgetMeter({ budget }: { budget: Budget | undefined }) {
    const spent = budget?.spent_cents ?? 0;
    const reserved = budget?.reserved_cents ?? 0;
    const limit = budget?.limit_cents ?? null;
    const scale = limit ?? Math.max(spent + reserved, 1);
    const share = (cents: number) => Math.min(100, (cents / scale) * 100);
    const used = limit ? (spent + reserved) / limit : null;
    const label =
        limit === null
            ? `Spent ${dollars(spent)} and reserved ${dollars(reserved)}, with no limit`
            : `Spent ${dollars(spent)} and reserved ${dollars(reserved)} of ${dollars(limit)}`;
    return (
        <div>
            <div className="mb-2 flex flex-wrap items-baseline justify-between gap-2">
                <p>
                    <span className="text-2xl font-semibold tabular-nums">{dollars(spent + reserved)}</span>{' '}
                    <span className="text-muted">
                        {limit === null ? 'used, no monthly limit' : `of ${dollars(limit)} this month`}
                    </span>
                </p>
                {used !== null && (
                    <span className={`text-sm font-medium tabular-nums ${used >= 0.8 ? 'text-ink' : 'text-muted'}`}>
                        {used >= 0.8 && '⚠ '}
                        {Math.round(used * 100)}%
                    </span>
                )}
            </div>
            <div className="flex h-2.5 gap-0.5 overflow-hidden rounded-full bg-paper" role="img" aria-label={label}>
                {spent > 0 && (
                    <span
                        className={`h-full ${SPENT}`}
                        style={{ width: `${share(spent)}%` }}
                        title={`Spent: ${dollars(spent)}`}
                    />
                )}
                {reserved > 0 && (
                    <span
                        className={`h-full ${RESERVED}`}
                        style={{ width: `${share(reserved)}%` }}
                        title={`Reserved by running agents: ${dollars(reserved)}`}
                    />
                )}
            </div>
            <ul className="mt-2 flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted">
                <li className="flex items-center gap-1.5">
                    <span className={`size-2.5 rounded-sm ${SPENT}`} aria-hidden="true" />
                    Spent {dollars(spent)}
                </li>
                <li className="flex items-center gap-1.5">
                    <span className={`size-2.5 rounded-sm ${RESERVED}`} aria-hidden="true" />
                    Reserved by running agents {dollars(reserved)}
                </li>
                {limit !== null && (
                    <li className="flex items-center gap-1.5">
                        <span className="size-2.5 rounded-sm border border-rule bg-paper" aria-hidden="true" />
                        Left {dollars(Math.max(0, limit - spent - reserved))}
                    </li>
                )}
            </ul>
            {used !== null && used >= 0.8 && (
                <p className="mt-2 text-xs">
                    A run that needs a model starts only if what is left covers its reservation.
                </p>
            )}
        </div>
    );
}

const classes = ['public', 'internal', 'confidential', 'restricted'];

const providerNames: Record<string, string> = { anthropic: 'Anthropic', openai: 'OpenAI', google: 'Google' };

/** A model route: its model, prices, the most sensitive code it may see, and whether its key is set. */
function RouteCard({ route, credentialSet }: { route: ModelRoute; credentialSet: boolean }) {
    const reach = classes.indexOf(route.max_data_class);
    const ownPlan = route.credential === OWN_PLAN;
    return (
        <li className="flex flex-col rounded-xl border border-rule bg-white p-4 shadow-sm">
            <div className="flex items-start gap-3">
                <Logo service={route.provider} name={providerNames[route.provider] ?? route.provider} />
                <div className="min-w-0">
                    <p className="font-medium">{route.name}</p>
                    <p className="text-xs break-all text-muted">
                        {providerNames[route.provider] ?? route.provider} ·{' '}
                        <code className="font-mono">{route.model}</code>
                    </p>
                </div>
            </div>
            {ownPlan ? (
                <>
                    <p className="mt-3 text-xs text-muted">Paid by whoever starts the run</p>
                    <p className="text-xs text-muted">
                        <span className="text-sm font-medium text-ink">Their own ChatGPT plan</span>, up to{' '}
                        <span className="tabular-nums">{tokens(route.run_token_limit ?? 0)}</span> tokens a run
                    </p>
                </>
            ) : (
                <>
                    <p className="mt-3 text-xs text-muted">Per million tokens</p>
                    <p className="flex gap-4 text-xs text-muted">
                        <span>
                            <span className="text-sm font-medium text-ink tabular-nums">
                                {perMillion(route.input_price)}
                            </span>{' '}
                            in
                        </span>
                        <span>
                            <span className="text-sm font-medium text-ink tabular-nums">
                                {perMillion(route.output_price)}
                            </span>{' '}
                            out
                        </span>
                    </p>
                </>
            )}
            <div className="mt-3">
                <p className="mb-1 text-xs text-muted">
                    Sees code up to <span className="font-medium text-ink">{route.max_data_class}</span>
                </p>
                <div className="flex gap-0.5" role="img" aria-label={`Sees code up to ${route.max_data_class}`}>
                    {classes.map((name, index) => (
                        <span
                            key={name}
                            title={name}
                            className={`h-1.5 flex-1 first:rounded-l-full last:rounded-r-full ${
                                index <= reach ? 'bg-sign' : 'bg-rule/70'
                            }`}
                        />
                    ))}
                </div>
            </div>
            <div className="mt-auto flex items-end justify-between gap-2 pt-4">
                {ownPlan ? (
                    <Link href="/accounts" className="flex items-center gap-1.5 text-xs text-sign hover:underline">
                        <Icon name="people" className="size-3.5" />
                        No key needed
                    </Link>
                ) : (
                    <div className="min-w-0 text-xs">
                        <p className={`flex items-center gap-1.5 ${credentialSet ? 'text-sign' : 'text-stop'}`}>
                            <Icon name={credentialSet ? 'key' : 'warning'} className="size-3.5" />
                            {credentialSet ? 'Key set' : 'Key not set on this server'}
                        </p>
                        <code className="block truncate font-mono text-muted">{route.credential}</code>
                    </div>
                )}
                <Form action={`/routes/${route.id}`} method="delete">
                    <button type="submit" className="text-xs text-stop hover:underline">
                        Remove
                    </button>
                </Form>
            </div>
        </li>
    );
}

export default function Index({ organizations, routes, budgets }: Props) {
    const draft = useDraft('route');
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
                const drafted = draft?.organization_id === organization.id ? draft.fields : null;
                return (
                    <div key={organization.id} className="mb-10">
                        <Section title={`${organization.name} · ${budget?.month ?? ''}`}>
                            <div className="grid gap-6 rounded-xl border border-rule bg-white p-5 text-sm shadow-sm lg:grid-cols-[1fr_auto] lg:items-end">
                                <BudgetMeter budget={budget} />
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
                                <ul className="grid gap-3 md:grid-cols-2 lg:grid-cols-3">
                                    {[...own]
                                        .sort(
                                            (a, b) =>
                                                a.route.input_price +
                                                a.route.output_price -
                                                (b.route.input_price + b.route.output_price),
                                        )
                                        .map(({ route, credential_set }) => (
                                            <RouteCard key={route.id} route={route} credentialSet={credential_set} />
                                        ))}
                                </ul>
                            )}
                        </Section>

                        {!own.some(({ route }) => route.credential === OWN_PLAN) && (
                            <div className="mb-8 flex flex-wrap items-center gap-4 rounded-xl border border-good bg-tint/60 p-4 text-sm">
                                <Logo service="openai" name="OpenAI" />
                                <p className="min-w-0 flex-1 basis-64">
                                    <span className="font-medium">Have a ChatGPT plan?</span>{' '}
                                    <span className="text-muted">
                                        Runs you start with Codex can use it, with no API key and no price per call.
                                    </span>
                                </p>
                                <Link
                                    href="/accounts"
                                    className="rounded-lg bg-sign px-4 py-2 font-medium text-white hover:bg-sign-deep"
                                >
                                    Use my plan
                                </Link>
                            </div>
                        )}

                        <Section title="Add or change a route with an API key">
                            {drafted && (
                                <DraftNote next="Add the prices from the provider's page, then press Save route. The key is read from the server, never typed here." />
                            )}
                            <Form
                                key={drafted ? 'drafted' : 'empty'}
                                action="/routes"
                                method="post"
                                onSuccess={draftSent}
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
                                            value={drafted?.name}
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
                                                defaultValue={drafted?.provider}
                                                className="w-full rounded border border-rule px-3 py-1.5"
                                            >
                                                <option value="anthropic">Anthropic</option>
                                                <option value="openai">OpenAI</option>
                                                <option value="google">Google (Gemini API)</option>
                                            </select>
                                        </div>
                                        <Field
                                            id={organization.id}
                                            name="model"
                                            label="Model"
                                            value={drafted?.model}
                                            error={errors.model}
                                        />
                                        <Field
                                            id={organization.id}
                                            name="base_url"
                                            label="Base URL"
                                            placeholder="https://api.anthropic.com"
                                            value={drafted?.base_url}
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
                                                defaultValue={drafted?.max_data_class ?? 'internal'}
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
                                            value={drafted?.credential}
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
    value,
    error,
}: {
    id: number;
    name: string;
    label: string;
    placeholder?: string;
    /** What it starts with. */
    value?: string;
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
                defaultValue={value}
                className="w-full rounded border border-rule px-3 py-1.5"
            />
            {error && <p className="text-xs text-stop">{error}</p>}
        </div>
    );
}
