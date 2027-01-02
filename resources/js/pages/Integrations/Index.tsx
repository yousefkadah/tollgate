import { Link, usePage } from '@inertiajs/react';
import { Fragment, type ReactNode, useEffect, useState } from 'react';

import Layout from '../../components/Layout';
import DraftNote from '../../components/helper/DraftNote';
import { useDraft } from '../../components/helper/store';
import { Icon } from '../../components/icons';
import { isCodeHost } from '../../components/integrations/accounts';
import AnotherAccount from '../../components/integrations/AnotherAccount';
import Connected from '../../components/integrations/Connected';
import GitHubCard from '../../components/integrations/GitHubCard';
import { GoesBack } from '../../components/integrations/GoesBack';
import ServiceSheet from '../../components/integrations/ServiceSheet';
import {
    type GithubSetup,
    type IntegrationRow,
    type OnePress,
    type Organization,
    type Question,
    type Waiting,
    families,
    services,
} from '../../components/integrations/services';
import { inOrder, stateOf } from '../../components/integrations/state';
import { useConnect } from '../../components/integrations/useConnect';
import { canSignIn } from '../../components/integrations/ways';
import Which from '../../components/integrations/Which';
import WithoutAccount from '../../components/integrations/WithoutAccount';
import { Logo } from '../../components/logos';
import { type Door, type DoorState, doorAction, doorNames } from '../../components/people/door';

/** A service that isn't connected, and the way to connect it. */
function Tile({
    provider,
    organization,
    onePress,
    wanted,
    open,
}: {
    provider: string;
    organization: number;
    onePress: OnePress | undefined;
    /** Whether someone came for this one. */
    wanted: boolean;
    open: (provider: string) => void;
}) {
    const service = services[provider];
    const { connect, straight, busy, error } = useConnect({ provider, organization, onePress, open });
    return (
        <li
            id={provider}
            className={`group flex flex-col rounded-2xl border p-4 ${
                wanted
                    ? 'border-sign bg-white shadow-sm'
                    : 'border-dashed border-muted/50 hover:border-solid hover:border-sign hover:bg-white'
            }`}
        >
            <div className="flex items-start gap-3">
                <span
                    className={
                        wanted ? undefined : 'opacity-50 grayscale group-hover:opacity-100 group-hover:grayscale-0'
                    }
                >
                    <Logo service={provider} name={service.name} size="size-11" />
                </span>
                <div className="min-w-0 flex-1">
                    <h4 className="font-semibold">{service.name}</h4>
                    <p className="mt-0.5 text-xs text-muted">{service.purpose}</p>
                    {straight && service.signIn?.needs && (
                        <p className="mt-1.5 text-xs text-muted">{service.signIn.needs}</p>
                    )}
                    {onePress === 'relayed' && (
                        <p className="mt-1.5 text-xs text-muted">
                            Your sign-in goes through Tollgate’s sign-in server. Your code never does.
                        </p>
                    )}
                </div>
            </div>
            {error && (
                <p role="alert" className="mt-3 text-xs text-stop">
                    {error}
                </p>
            )}
            <div className="mt-auto flex items-center justify-between gap-3 pt-4">
                {straight ? (
                    <button
                        type="button"
                        onClick={() => open(provider)}
                        className="text-xs text-muted hover:text-sign hover:underline"
                    >
                        Another way
                        <span className="sr-only"> to connect {service.name}</span>
                    </button>
                ) : (
                    <span className="text-xs text-muted">
                        {canSignIn(provider, onePress) ? !onePress && 'Set up once' : 'Needs a token'}
                    </span>
                )}
                <button
                    type="button"
                    onClick={() => void connect()}
                    disabled={busy}
                    className={`inline-flex items-center gap-1.5 rounded-lg border border-sign px-4 py-1.5 text-sm font-medium disabled:opacity-60 ${
                        wanted
                            ? 'bg-sign text-white hover:bg-sign-deep'
                            : 'bg-white text-sign hover:bg-sign hover:text-white'
                    }`}
                >
                    {busy ? 'Opening…' : 'Connect'}
                    <span className="sr-only"> {service.name}</span>
                    {straight && !busy && <Icon name="arrow" className="size-3.5" />}
                </button>
            </div>
        </li>
    );
}

interface SignIn {
    organization_id: number;
    door: Door;
    state: DoorState;
}

const accounts: Record<Door, { title: string; off: string; on: string }> = {
    microsoft: {
        title: 'Microsoft 365',
        off: 'Your team signs in with their work email, and needs no password here.',
        on: 'Your team can sign in with their work email.',
    },
    github: {
        title: 'GitHub',
        off: 'Your developers sign in with the account they use for your code, and need no password here.',
        on: 'The members of your organization can sign in with their account.',
    },
};

/** The company's accounts, which let people in rather than work. */
function PeopleSignIn({ signIns }: { signIns: SignIn[] }) {
    return (
        <section aria-labelledby="sign-in">
            <Heading id="sign-in" title="How your people sign in" />
            <ul className="grid gap-3 lg:grid-cols-2">
                {signIns.map(({ door, state }) => (
                    <li
                        key={door}
                        className="flex flex-wrap items-center gap-4 rounded-2xl border border-rule bg-white p-4 shadow-sm"
                    >
                        <Logo service={door} name={doorNames[door]} size="size-11" />
                        <div className="min-w-0 flex-1 basis-48">
                            <h3 className="font-semibold">{accounts[door].title}</h3>
                            <p className="mt-0.5 text-sm text-muted">
                                {state === 'waits'
                                    ? 'It works. Your team can use it once a second person agrees.'
                                    : state === 'untried'
                                      ? 'It is set up. Try it once with your own account.'
                                      : accounts[door][state]}
                            </p>
                        </div>
                        <Link
                            href={`/people/${door}`}
                            className="inline-flex items-center gap-1.5 rounded-lg border border-sign bg-white px-4 py-1.5 text-sm font-medium text-sign hover:bg-sign hover:text-white"
                        >
                            {doorAction[state]}
                            <span className="sr-only"> for {accounts[door].title}</span>
                            <Icon name="arrow" className="size-3.5" />
                        </Link>
                    </li>
                ))}
            </ul>
        </section>
    );
}

function Heading({ id, title, count, children }: { id: string; title: string; count?: number; children?: ReactNode }) {
    return (
        <div className="mb-3 flex flex-wrap items-center gap-x-3 gap-y-1">
            <h2 id={id} className="text-lg font-semibold">
                {title}
            </h2>
            {count !== undefined && (
                <span className="rounded-full bg-tint px-2.5 py-0.5 text-sm font-semibold text-sign">{count}</span>
            )}
            {children}
        </div>
    );
}

const all = ['github', ...families.flatMap((family) => family.services)];

export default function Index({
    organizations,
    integrations,
    github_setups,
    question,
    adds_projects,
    without_account,
    sign_ins,
    one_press,
    comes_back_to,
}: {
    organizations: Organization[];
    integrations: IntegrationRow[];
    github_setups: GithubSetup[];
    /** Asked of someone who came back from a service, before it is connected. */
    question: Question | null;
    /** The organizations this person may add a project to. */
    adds_projects: number[];
    /** Projects on a code host whose account is gone. */
    without_account: Waiting[];
    /** Where this person may let people sign in with a company account, and whether that is on. */
    sign_ins: SignIn[];
    /** The services that know Tollgate, or take it in by themselves. */
    one_press: Record<string, OnePress | undefined>;
    /** Where each service sends people back to, for telling those that don't know Tollgate. */
    comes_back_to: Record<string, string>;
}) {
    const draft = useDraft('integration');
    // Another page, or a link, may send someone here for one organization and one service.
    const query = new URLSearchParams(usePage().url.split(/[?#]/)[1]);
    const named = organizations.find(({ id }) => id === Number(query.get('organization'))) ?? organizations[0];
    const wanted = query.get('connect');
    const [chosen, setChosen] = useState(draft?.organization_id ?? question?.organization_id ?? named?.id);
    // GitHub needs no form filled in.
    const oneClick = draft?.fields.provider === 'github';
    const server = oneClick ? draft?.fields.url : undefined;
    const [open, setOpen] = useState<{ provider: string; row?: IntegrationRow } | null>(
        draft && !oneClick ? { provider: draft.fields.provider } : null,
    );
    const here = (row: { organization_id: number }) => row.organization_id === chosen;
    const connected = inOrder(integrations.filter(here), all);
    const rows = (provider: string) => connected.filter((row) => row.provider === provider);
    const row = (provider: string): IntegrationRow | undefined => rows(provider)[0];
    const show = (provider: string, row?: IntegrationRow) => setOpen({ provider, row });
    // A tracker is connected once, so its panel always changes the one there is.
    const opened = open && (open.row ?? (isCodeHost(open.provider) ? undefined : row(open.provider)));
    const stopped = connected.filter((row) => stateOf(row) === 'stopped').length;
    const setup = github_setups.find(here);
    const asked = question && here(question) ? question : undefined;
    const almost = [setup && 'github', asked?.provider];
    const signIns = sign_ins.filter(here);
    const absent = all.filter((provider) => !row(provider) && !almost.includes(provider));
    const missing = families
        .map((family) => ({ ...family, services: family.services.filter((provider) => absent.includes(provider)) }))
        .filter((family) => family.services.length > 0);
    useEffect(() => {
        if (!wanted || !all.includes(wanted)) return;
        // Once the page has gone to its top, as it does after each visit.
        const timer = setTimeout(() => document.getElementById(wanted)?.scrollIntoView({ block: 'center' }));
        return () => clearTimeout(timer);
    }, [wanted]);
    return (
        <Layout title="Integrations">
            <div className="mb-6 flex flex-wrap items-end justify-between gap-4">
                <div>
                    <h1 className="text-2xl font-semibold">Integrations</h1>
                    <p className="mt-1 max-w-2xl text-sm text-muted">
                        Press Connect, allow Tollgate there, and you come straight back. You can take it back at any
                        time.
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
                    <GoesBack rows={connected} />
                    {oneClick && !row('github')?.has_token && (
                        <DraftNote next="Press Connect GitHub, and allow it there." />
                    )}
                    <div className="space-y-10">
                        <WithoutAccount projects={without_account.filter(here)} rows={connected} />
                        {(setup || asked) && (
                            <section aria-labelledby="almost">
                                <Heading id="almost" title="Almost connected" />
                                <div className="space-y-4">
                                    {asked && <Which question={asked} />}
                                    {setup && (
                                        <GitHubCard
                                            key={`github-${chosen}`}
                                            organization={chosen}
                                            setup={setup}
                                            at={server}
                                            byHand={() => show('github')}
                                        />
                                    )}
                                </div>
                            </section>
                        )}
                        <section aria-labelledby="connected">
                            <Heading id="connected" title="Connected" count={connected.length - stopped}>
                                {stopped > 0 && (
                                    <span className="flex items-center gap-1.5 text-sm font-medium text-stop">
                                        <Icon name="warning" />
                                        {stopped} stopped working
                                    </span>
                                )}
                            </Heading>
                            {connected.length > 0 ? (
                                <ul className="space-y-4">
                                    {connected.map((row, index) => {
                                        const { id, provider } = row;
                                        const there = rows(provider);
                                        const last = connected.findLastIndex((one) => one.provider === provider);
                                        return (
                                            <Fragment key={id}>
                                                <Connected
                                                    row={row}
                                                    onePress={one_press[provider]}
                                                    addsProjects={adds_projects.includes(chosen)}
                                                    beside={there.length > 1}
                                                    open={show}
                                                />
                                                {isCodeHost(provider) && index === last && (
                                                    <AnotherAccount
                                                        provider={provider}
                                                        rows={there}
                                                        organization={chosen}
                                                        onePress={one_press[provider]}
                                                        asked={provider === 'github' && oneClick}
                                                        at={server}
                                                        open={show}
                                                    />
                                                )}
                                            </Fragment>
                                        );
                                    })}
                                </ul>
                            ) : (
                                <p className="rounded-2xl border border-dashed border-muted/50 p-5 text-sm text-muted">
                                    Nothing yet. What you connect below moves up here.
                                </p>
                            )}
                        </section>
                        {absent.length > 0 && (
                            <section aria-labelledby="missing">
                                <Heading id="missing" title="Not connected" count={absent.length} />
                                <div className="space-y-7">
                                    {absent.includes('github') && (
                                        <GitHubCard
                                            key={`github-${chosen}`}
                                            organization={chosen}
                                            setup={undefined}
                                            at={server}
                                            byHand={() => show('github')}
                                        />
                                    )}
                                    {missing.map((family) => (
                                        <div key={family.label}>
                                            <div className="mb-2 flex flex-wrap items-baseline gap-x-3">
                                                <h3 className="text-sm font-semibold">{family.label}</h3>
                                                <p className="text-xs text-muted">{family.note}</p>
                                            </div>
                                            <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
                                                {family.services.map((provider) => (
                                                    <Tile
                                                        key={`${provider}-${chosen}`}
                                                        provider={provider}
                                                        organization={chosen}
                                                        onePress={one_press[provider]}
                                                        wanted={provider === wanted}
                                                        open={show}
                                                    />
                                                ))}
                                            </ul>
                                        </div>
                                    ))}
                                </div>
                            </section>
                        )}
                        {signIns.length > 0 && <PeopleSignIn signIns={signIns} />}
                    </div>
                    {open && (
                        <ServiceSheet
                            key={`${open.provider}-${opened?.id}-${chosen}`}
                            provider={open.provider}
                            organization={chosen}
                            row={opened ?? undefined}
                            beside={rows(open.provider).some((other) => other.id !== opened?.id)}
                            onePress={one_press[open.provider]}
                            comesBackTo={comes_back_to[open.provider]}
                            drafted={draft?.fields.provider === open.provider ? draft.fields : null}
                            close={() => setOpen(null)}
                        />
                    )}
                </>
            )}
        </Layout>
    );
}
