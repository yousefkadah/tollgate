import { Link, router } from '@inertiajs/react';
import { useState } from 'react';

import Layout from '../../components/Layout';
import { words } from '../../components/api';
import DraftNote from '../../components/helper/DraftNote';
import { useDraft } from '../../components/helper/store';
import { Icon } from '../../components/icons';
import Disconnect from '../../components/integrations/Disconnect';
import GitHubCard from '../../components/integrations/GitHubCard';
import ServiceSheet from '../../components/integrations/ServiceSheet';
import { signIn } from '../../components/integrations/SignIn';
import {
    type GithubSetup,
    type IntegrationRow,
    type Organization,
    families,
    services,
} from '../../components/integrations/services';
import { Logo } from '../../components/logos';

/** One service: whose connection it is and what it reaches, or the way to connect it. */
function Tile({
    provider,
    organization,
    row,
    registered,
    addsProjects,
    open,
}: {
    provider: string;
    organization: number;
    row: IntegrationRow | undefined;
    /** Whether Tollgate has an app there, so one press goes straight to it. */
    registered: boolean;
    addsProjects: boolean;
    open: (provider: string) => void;
}) {
    const service = services[provider];
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const problem = row && !row.has_token ? 'Its token is missing.' : (row?.settings.problem ?? null);
    const state = !row ? 'off' : problem ? 'broken' : 'on';
    const straight = service.app && registered && !service.address?.everyone && !service.app.code && !row?.settings.url;
    const connect = async () => {
        if (!straight) return open(provider);
        setBusy(true);
        setError(null);
        try {
            await signIn(organization, provider);
        } catch (failed) {
            setError(words(failed));
        }
        setBusy(false);
    };
    const check = () =>
        row &&
        router.post(
            `/integrations/${row.id}/check`,
            {},
            { preserveScroll: true, onStart: () => setBusy(true), onFinish: () => setBusy(false) },
        );
    const about = [row?.settings.who, row?.settings.reaches].filter(Boolean).join(' · ');
    const host = families[0].services.includes(provider);
    return (
        <li
            className={`flex flex-col rounded-2xl border bg-white p-5 shadow-sm ${
                { on: 'border-good ring-1 ring-good/50', off: 'border-rule', broken: 'border-stop/60' }[state]
            }`}
        >
            <div className="flex items-start gap-3">
                <Logo service={provider} name={service.name} size="size-11" />
                <div className="min-w-0 flex-1">
                    <h3 className="font-semibold">{service.name}</h3>
                    <p className="mt-0.5 text-xs break-words text-muted">
                        {row ? about || row.settings.url || 'With a token' : service.purpose}
                    </p>
                </div>
                {row && (
                    <span
                        className={`flex shrink-0 items-center gap-1 rounded-full px-2 py-0.5 text-xs font-medium ${
                            problem ? 'bg-stop/10 text-stop' : 'bg-tint text-sign'
                        }`}
                    >
                        <Icon name={problem ? 'warning' : 'connected'} className="size-3.5" />
                        {problem ? 'Stopped' : 'Connected'}
                    </span>
                )}
            </div>
            {(problem ?? error) && (
                <p role="alert" className="mt-3 text-xs text-stop">
                    {problem ?? error}
                </p>
            )}
            <div className="mt-auto flex flex-wrap items-center gap-x-4 gap-y-2 pt-4">
                {state === 'on' ? (
                    <>
                        {host && addsProjects && (
                            <Link
                                href={`/organizations/${organization}/projects/create?host=${provider}`}
                                className="inline-flex items-center gap-1.5 rounded-lg bg-sign px-3 py-1.5 text-sm font-medium text-white hover:bg-sign-deep"
                            >
                                <Icon name="plus" className="size-3.5" />
                                Add a project
                            </Link>
                        )}
                        <button
                            type="button"
                            onClick={check}
                            disabled={busy}
                            className="rounded-lg border border-rule px-3 py-1.5 text-sm hover:bg-paper disabled:opacity-60"
                        >
                            {busy ? 'Checking…' : 'Check'}
                            <span className="sr-only"> {service.name}</span>
                        </button>
                        <button
                            type="button"
                            onClick={() => open(provider)}
                            className="text-sm text-muted hover:text-sign hover:underline"
                        >
                            Change
                            <span className="sr-only"> {service.name}</span>
                        </button>
                    </>
                ) : (
                    <button
                        type="button"
                        onClick={() => void connect()}
                        disabled={busy}
                        className="inline-flex items-center gap-1.5 rounded-lg bg-sign px-4 py-1.5 text-sm font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                    >
                        {busy ? 'Opening…' : row ? 'Connect again' : 'Connect'}
                        <span className="sr-only"> {service.name}</span>
                        {service.app && !busy && <Icon name="arrow" className="size-3.5" />}
                    </button>
                )}
                {row && (
                    <span className="ml-auto">
                        <Disconnect row={row} name={service.name} />
                    </span>
                )}
            </div>
        </li>
    );
}

export default function Index({
    organizations,
    integrations,
    github_setups,
    adds_projects,
    registered,
}: {
    organizations: Organization[];
    integrations: IntegrationRow[];
    github_setups: GithubSetup[];
    /** The organizations this person may add a project to. */
    adds_projects: number[];
    /** The services Tollgate has an app with. */
    registered: string[];
}) {
    const draft = useDraft('integration');
    const [chosen, setChosen] = useState(draft?.organization_id ?? organizations[0]?.id);
    // GitHub needs no form filled in, unless it is a server of their own.
    const oneClick = draft?.fields.provider === 'github' && !draft.fields.url;
    const [open, setOpen] = useState<string | null>(draft && !oneClick ? draft.fields.provider : null);
    const here = (row: { organization_id: number }) => row.organization_id === chosen;
    const row = (provider: string) => integrations.find((row) => here(row) && row.provider === provider);
    return (
        <Layout title="Integrations">
            <div className="mb-6 flex flex-wrap items-end justify-between gap-4">
                <div>
                    <h1 className="text-2xl font-semibold">Integrations</h1>
                    <p className="mt-1 max-w-2xl text-sm text-muted">
                        Connect a service once, and every project can use it. You allow Tollgate there, and can take it
                        back at any time.
                    </p>
                </div>
                {organizations.length > 1 && (
                    <label className="text-sm">
                        <span className="mb-1 block text-muted">Organization</span>
                        <select
                            value={chosen}
                            onChange={(event) => setChosen(Number(event.target.value))}
                            className="rounded-lg border border-rule bg-white px-3 py-2"
                        >
                            {organizations.map((organization) => (
                                <option key={organization.id} value={organization.id}>
                                    {organization.name}
                                </option>
                            ))}
                        </select>
                    </label>
                )}
            </div>
            {chosen === undefined ? (
                <p className="rounded-xl border border-rule bg-white p-5 text-sm">
                    Only a chief engineer can connect services.
                </p>
            ) : (
                <>
                    {oneClick && !row('github')?.has_token && (
                        <DraftNote next="Press Connect GitHub, and allow it there." />
                    )}
                    <GitHubCard
                        key={`github-${chosen}`}
                        organization={chosen}
                        row={row('github')}
                        setup={github_setups.find(here)}
                        addsProjects={adds_projects.includes(chosen)}
                        byHand={() => setOpen('github')}
                    />
                    <div className="mt-8 space-y-7">
                        {families.map((family) => (
                            <section key={family.label} aria-label={family.label}>
                                <div className="mb-2 flex flex-wrap items-baseline gap-x-3">
                                    <h2 className="font-semibold">{family.label}</h2>
                                    <p className="text-xs text-muted">{family.note}</p>
                                </div>
                                <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
                                    {family.services.map((provider) => (
                                        <Tile
                                            key={`${provider}-${chosen}`}
                                            provider={provider}
                                            organization={chosen}
                                            row={row(provider)}
                                            registered={registered.includes(provider)}
                                            addsProjects={adds_projects.includes(chosen)}
                                            open={setOpen}
                                        />
                                    ))}
                                </ul>
                            </section>
                        ))}
                    </div>
                    {open && (
                        <ServiceSheet
                            key={`${open}-${chosen}`}
                            provider={open}
                            organization={chosen}
                            row={row(open)}
                            registered={registered.includes(open)}
                            drafted={draft?.fields.provider === open ? draft.fields : null}
                            close={() => setOpen(null)}
                        />
                    )}
                </>
            )}
        </Layout>
    );
}
