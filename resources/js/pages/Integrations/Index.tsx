import { useState } from 'react';

import Layout from '../../components/Layout';
import DraftNote from '../../components/helper/DraftNote';
import { useDraft } from '../../components/helper/store';
import { Icon } from '../../components/icons';
import Disconnect from '../../components/integrations/Disconnect';
import GitHubCard from '../../components/integrations/GitHubCard';
import ServiceSheet from '../../components/integrations/ServiceSheet';
import {
    type GithubSetup,
    type IntegrationRow,
    type Organization,
    families,
    services,
} from '../../components/integrations/services';
import { Logo } from '../../components/logos';
import { Dot } from '../../components/overview';

function Tile({
    provider,
    row,
    open,
}: {
    provider: string;
    row: IntegrationRow | undefined;
    open: (provider: string) => void;
}) {
    const service = services[provider];
    const state = !row ? 'off' : row.has_token ? 'on' : 'broken';
    return (
        <li
            className={`flex flex-col rounded-xl border bg-white p-4 shadow-sm ${
                state === 'on' ? 'border-good ring-1 ring-good/50' : 'border-rule'
            }`}
        >
            <div className="flex items-center gap-3">
                <Logo service={provider} name={service.name} size="size-10" />
                <div className="min-w-0">
                    <h3 className="font-medium">{service.name}</h3>
                    <span
                        className={`mt-0.5 flex items-center gap-1.5 text-xs ${
                            { off: 'text-muted', on: 'text-sign', broken: 'text-stop' }[state]
                        }`}
                    >
                        {state === 'off' ? (
                            <Dot color="bg-rule" size="size-2" />
                        ) : (
                            <Icon name={state === 'on' ? 'connected' : 'warning'} className="size-3.5" />
                        )}
                        {{ off: 'Not connected', on: 'Connected', broken: 'No token' }[state]}
                    </span>
                </div>
            </div>
            <p className="mt-2 text-xs text-muted">{service.purpose}</p>
            {row?.settings.url && <p className="mt-2 truncate text-xs text-muted">{row.settings.url}</p>}
            <div className="mt-auto flex items-center justify-between gap-3 pt-3">
                <button
                    type="button"
                    onClick={() => open(provider)}
                    className={`rounded-md px-3 py-1 text-sm ${
                        row ? 'border border-rule hover:bg-paper' : 'bg-sign text-white hover:bg-sign-deep'
                    }`}
                >
                    {row ? 'Update' : 'Connect'}
                    <span className="sr-only"> {service.name}</span>
                </button>
                {row && <Disconnect row={row} name={service.name} />}
            </div>
        </li>
    );
}

export default function Index({
    organizations,
    integrations,
    github_setups,
    adds_projects,
}: {
    organizations: Organization[];
    integrations: IntegrationRow[];
    github_setups: GithubSetup[];
    /** The organizations this person may add a project to. */
    adds_projects: number[];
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
                        Connect a service once, and every project can use it. Keys are encrypted and never shown again.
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
                                        <Tile key={provider} provider={provider} row={row(provider)} open={setOpen} />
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
                            drafted={draft?.fields.provider === open ? draft.fields : null}
                            close={() => setOpen(null)}
                        />
                    )}
                </>
            )}
        </Layout>
    );
}
