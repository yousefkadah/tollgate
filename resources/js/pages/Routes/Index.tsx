import { Form, Link } from '@inertiajs/react';
import { useState } from 'react';

import CommandBox from '../../components/CommandBox';
import Layout, { Section } from '../../components/Layout';
import DraftNote from '../../components/helper/DraftNote';
import { draftSent, useDraft } from '../../components/helper/store';
import { Icon } from '../../components/icons';
import { Logo } from '../../components/logos';
import { Asked, type AskedValues } from '../../components/routes/Asked';
import { ClaudePlan, type OwnClaude } from '../../components/routes/ClaudePlan';
import { OWN_PLAN, tokens } from '../../components/tokens';
import type { ModelRoute } from '../../types';

interface Budget {
    organization_id: number;
    month: string;
    limit_cents: number | null;
    reserved_cents: number;
    spent_cents: number;
}

interface Group {
    id: number;
    name: string;
    may_manage: boolean;
    /** Whether one person works here, whose word is enough. */
    alone: boolean;
}

interface Props {
    organizations: Group[];
    routes: Listed[];
    budgets: Budget[];
    keys: Key[];
    /** Their own Claude Code, for whoever has this Tollgate to themselves. */
    claude: OwnClaude | null;
}

interface Listed {
    route: ModelRoute;
    credential_set: boolean;
    /** Why the route's calls may not carry the key it names, and what to do about it. */
    key_refused: string | null;
    /** What waits for a second person. */
    asked: AskedValues | null;
    may_manage: boolean;
}

/** A key routes may use, named by whoever runs Tollgate. */
interface Key {
    name: string;
    /** The only servers it goes to. */
    hosts: string[];
    set: boolean;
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

/** The key each provider's own server takes. */
const usualKeys: Record<string, string> = {
    anthropic: 'ANTHROPIC_API_KEY',
    openai: 'OPENAI_API_KEY',
    google: 'GEMINI_API_KEY',
};

/** A model route: its model, prices, the most sensitive code it may see, and how its key stands. */
function RouteCard({ route, credential_set: credentialSet, key_refused: refused, asked, may_manage: manages }: Listed) {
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
                            {refused ? 'Key not used' : credentialSet ? 'Key set' : 'Key not set on this server'}
                        </p>
                        <code className="block truncate font-mono text-muted">{route.credential}</code>
                        {refused && <p className="mt-1 break-words text-ink">{refused}</p>}
                    </div>
                )}
                {manages && (
                    <Form action={`/routes/${route.id}`} method="delete">
                        <button type="submit" className="text-xs text-stop hover:underline">
                            Remove
                        </button>
                    </Form>
                )}
            </div>
            {asked && <Asked route={route} asked={asked} />}
        </li>
    );
}

/** Which keys routes may use, and the servers each goes to. */
function Keys({ keys }: { keys: Key[] }) {
    return (
        <>
            <ul className="grid gap-3 md:grid-cols-2 lg:grid-cols-3">
                {keys.map((key) => (
                    <li key={key.name} className="rounded-xl border border-rule bg-white p-4 text-sm shadow-sm">
                        <p className="flex items-center gap-2">
                            <Icon name="key" className={`size-4 shrink-0 ${key.set ? 'text-sign' : 'text-muted'}`} />
                            <code className="min-w-0 flex-1 truncate font-mono text-xs" title={key.name}>
                                {key.name}
                            </code>
                            <span
                                className={`shrink-0 rounded-full px-2 py-0.5 text-xs ${key.set ? 'bg-tint text-sign' : 'bg-paper text-muted'}`}
                            >
                                {key.set ? 'Set' : 'Not set'}
                            </span>
                        </p>
                        <p className="mt-2 text-xs text-muted">Goes only to</p>
                        <ul className="text-xs">
                            {key.hosts.map((host) => (
                                <li key={host} className="font-mono break-all">
                                    {host}
                                </li>
                            ))}
                        </ul>
                    </li>
                ))}
            </ul>
            <details className="mt-3 text-sm">
                <summary className="cursor-pointer text-sign">Use another key or another server</summary>
                <p className="mt-2 mb-2 max-w-2xl text-muted">
                    Whoever runs Tollgate adds a line like this to its <code className="font-mono">.env</code>, with
                    commas between several, and starts it again. The key itself goes on a line of its own.
                </p>
                <CommandBox command="TOLLGATE_MODEL_KEY_HOSTS=MY_MODELS_KEY=models.example.com" />
            </details>
        </>
    );
}

const apis = [
    ['anthropic', 'Anthropic'],
    ['openai', 'OpenAI'],
    ['google', 'Google (Gemini API)'],
] as const;

/** Which API a route speaks, the key it uses and where that key goes. Picking one fills in the next. */
function Upstream({
    id,
    keys,
    drafted,
    errors,
}: {
    id: number;
    keys: Key[];
    drafted: Record<string, string> | null;
    errors: Partial<Record<string, string>>;
}) {
    const pairs = keys.flatMap((key) => key.hosts.map((host) => ({ name: key.name, host, set: key.set })));
    const usual = (provider: string) => pairs.findIndex((pair) => pair.name === usualKeys[provider]);
    const start = drafted?.provider ?? 'anthropic';
    const [provider, setProvider] = useState(start);
    const [picked, setPicked] = useState(usual(start));
    const [address, setAddress] = useState(drafted?.base_url ?? `https://${pairs[usual(start)]?.host ?? ''}`);
    const pick = (index: number) => {
        setPicked(index);
        setAddress(`https://${pairs[index]?.host ?? ''}`);
    };
    const select = 'w-full rounded border border-rule bg-white px-3 py-1.5';
    return (
        <>
            <div>
                <label htmlFor={`provider-${id}`} className="mb-1 block text-xs text-muted">
                    API
                </label>
                <select
                    id={`provider-${id}`}
                    name="provider"
                    value={provider}
                    onChange={(event) => {
                        setProvider(event.target.value);
                        pick(usual(event.target.value));
                    }}
                    className={select}
                >
                    {apis.map(([value, label]) => (
                        <option key={value} value={value}>
                            {label}
                        </option>
                    ))}
                </select>
            </div>
            <div>
                <label htmlFor={`key-${id}`} className="mb-1 block text-xs text-muted">
                    Key, and the server it goes to
                </label>
                <select
                    id={`key-${id}`}
                    value={picked}
                    onChange={(event) => pick(Number(event.target.value))}
                    className={select}
                >
                    {pairs.map((pair, index) => (
                        <option key={`${pair.name} ${pair.host}`} value={index}>
                            {pair.name} → {pair.host}
                            {pair.set ? '' : ' (not set)'}
                        </option>
                    ))}
                </select>
                <input type="hidden" name="credential" value={`env:${pairs[picked]?.name ?? ''}`} />
                {errors.credential && <p className="text-xs text-stop">{errors.credential}</p>}
            </div>
            <div>
                <label htmlFor={`base_url-${id}`} className="mb-1 block text-xs text-muted">
                    Base URL
                </label>
                <input
                    id={`base_url-${id}`}
                    name="base_url"
                    value={address}
                    onChange={(event) => setAddress(event.target.value)}
                    className="w-full rounded border border-rule px-3 py-1.5"
                />
                {errors.base_url && <p className="text-xs text-stop">{errors.base_url}</p>}
            </div>
        </>
    );
}

export default function Index({ organizations, routes, budgets, keys, claude }: Props) {
    const draft = useDraft('route');
    if (organizations.length === 0) {
        return (
            <Layout title="Models">
                <p className="rounded border border-dashed border-rule bg-white p-8 text-center text-muted">
                    Chief engineers manage model routes and budgets, and rule approvers agree to them.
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
            {claude && <ClaudePlan {...claude} />}

            {organizations.map((organization) => {
                const budget = budgets.find((b) => b.organization_id === organization.id);
                const own = routes.filter(({ route }) => route.organization_id === organization.id);
                const drafted = draft?.organization_id === organization.id ? draft.fields : null;
                return (
                    <div key={organization.id} className="mb-10">
                        <Section title={`${organization.name} · ${budget?.month ?? ''}`}>
                            <div className="grid gap-6 rounded-xl border border-rule bg-white p-5 text-sm shadow-sm lg:grid-cols-[1fr_auto] lg:items-end">
                                <BudgetMeter budget={budget} />
                                {organization.may_manage && (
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
                                )}
                            </div>
                        </Section>

                        <Section title="Routes">
                            {own.length === 0 ? (
                                <p className="rounded border border-dashed border-rule bg-white p-4 text-sm text-muted">
                                    No routes, so agents run with no network at all.
                                </p>
                            ) : (
                                <ul className="grid items-start gap-3 md:grid-cols-2 lg:grid-cols-3">
                                    {[...own]
                                        .sort(
                                            (a, b) =>
                                                a.route.input_price +
                                                a.route.output_price -
                                                (b.route.input_price + b.route.output_price),
                                        )
                                        .map((listed) => (
                                            <RouteCard key={listed.route.id} {...listed} />
                                        ))}
                                </ul>
                            )}
                        </Section>

                        {organization.may_manage && !own.some(({ route }) => route.credential === OWN_PLAN) && (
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

                        <Section title="Keys on this server">
                            <Keys keys={keys} />
                        </Section>

                        {organization.may_manage && (
                            <Section title="Add or change a route with an API key">
                                {!organization.alone && (
                                    <p className="mb-3 flex items-start gap-2 text-sm text-muted">
                                        <Icon name="people" className="mt-0.5 size-4 shrink-0 text-sign" />
                                        A new route, another server or key, or more sensitive code waits until someone
                                        else who approves rules agrees. Prices and the model&apos;s name change at once.
                                    </p>
                                )}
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
                                            <Field
                                                id={organization.id}
                                                name="model"
                                                label="Model"
                                                value={drafted?.model}
                                                error={errors.model}
                                            />
                                            <Upstream
                                                id={organization.id}
                                                keys={keys}
                                                drafted={drafted}
                                                errors={errors}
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
                        )}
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
