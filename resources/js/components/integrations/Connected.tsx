import { Link, router } from '@inertiajs/react';

import { Icon } from '../icons';
import { Logo } from '../logos';
import { ProjectLink } from '../projects/Mark';
import { isSource } from '../projects/hears';
import { ago } from '../progress';
import Disconnect from './Disconnect';
import { Connect } from './GitHubCard';
import HeardBy from './HeardBy';
import { type IntegrationRow, type OnePress, families, services } from './services';
import { problemOf, reached, isTracker } from './state';
import { useConnect } from './useConnect';

const NAMED = 6;

const plain =
    'inline-flex items-center gap-2 rounded-lg border border-rule bg-white px-4 py-2 text-sm hover:border-sign hover:text-sign';
const strong =
    'inline-flex items-center gap-2 rounded-lg bg-sign px-4 py-2 text-sm font-medium text-white hover:bg-sign-deep';

/** One connected service: whose it is, which projects use it, and everything to do with it. */
export default function Connected({
    row,
    onePress,
    addsProjects,
    beside,
    open,
}: {
    row: IntegrationRow;
    onePress: OnePress | undefined;
    addsProjects: boolean;
    /** Whether other accounts of the same service are connected. */
    beside: boolean;
    /** Opens the panel that connects a service. */
    open: (provider: string, row?: IntegrationRow) => void;
}) {
    const { provider, settings, uses, organization_id: organization } = row;
    const { name: service } = services[provider];
    const named = beside && row.account !== null;
    const name = named ? `${service} as ${row.account}` : service;
    const problem = problemOf(row);
    const { connect, straight, error } = useConnect({ provider, organization, row, onePress, open });
    // What just went wrong says more than what did before.
    const wrong = error ?? problem;
    const github = provider === 'github';
    const host = github || families[0].services.includes(provider);
    // GitHub's app has no token, and signs in with its own key.
    const byApp = Boolean(settings.account);
    return (
        <li
            // Where a project's page leads to. A code host can be connected several times.
            id={isSource(provider) ? provider : undefined}
            className={`scroll-mt-20 rounded-2xl border border-l-8 bg-white p-5 shadow-sm lg:scroll-mt-6 ${problem ? 'border-stop' : 'border-sign'}`}
        >
            <div className="flex flex-wrap items-start gap-4">
                <span className="relative">
                    <Logo service={provider} name={service} size="size-14" />
                    <span
                        aria-hidden="true"
                        className={`absolute -right-2 -bottom-2 grid size-6 place-items-center rounded-full text-white ring-2 ring-white ${problem ? 'bg-stop' : 'bg-sign'}`}
                    >
                        <Icon name={problem ? 'warning' : 'check'} className="size-3.5" />
                    </span>
                </span>
                <div className="min-w-0 flex-1 basis-56">
                    <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                        <h3 className="text-lg font-semibold">
                            {service}
                            {named && <span className="font-normal break-all text-muted"> · {row.account}</span>}
                        </h3>
                        <span
                            className={`rounded-full px-2.5 py-0.5 text-xs font-semibold ${problem ? 'bg-stop text-white' : 'bg-good text-ink'}`}
                        >
                            {problem ? 'Stopped working' : 'Connected'}
                        </span>
                    </div>
                    <p className="mt-0.5 text-sm break-words">{reached(row, named)}</p>
                </div>
                {host && addsProjects && !problem && (
                    <Link
                        href={`/organizations/${organization}/projects/create?host=${provider}&integration_id=${row.id}`}
                        className={strong}
                    >
                        <Icon name="plus" />
                        Add a project
                        {named && <span className="sr-only"> from {row.account}</span>}
                    </Link>
                )}
            </div>
            {wrong && (
                <p role="alert" className="mt-4 text-sm text-stop">
                    {wrong}
                </p>
            )}
            {/* A source of signals that nobody uses asks for a project instead. */}
            <div className="mt-4 flex flex-wrap items-center gap-2 text-sm empty:hidden">
                {uses.projects.length > 0 ? (
                    <>
                        <span className="text-muted">Used by</span>
                        {uses.projects.slice(0, NAMED).map((project) => (
                            <ProjectLink key={project.id} id={project.id} name={project.name} />
                        ))}
                        {uses.projects.length > NAMED && (
                            <span className="text-muted">and {uses.projects.length - NAMED} more</span>
                        )}
                    </>
                ) : isSource(provider) && !problem ? null : (
                    <span className="text-muted">
                        {uses.rules
                            ? `Your rules are read from ${uses.rules}.`
                            : isTracker(provider)
                              ? 'No project had a ticket from it in the last 90 days.'
                              : 'No project uses it yet.'}
                    </span>
                )}
            </div>
            {isSource(provider) && !problem && (
                <HeardBy source={provider} organization={organization} projects={uses.projects} />
            )}
            <div className="mt-4 flex flex-wrap items-center gap-3 border-t border-rule pt-4">
                {problem &&
                    (github ? (
                        <Connect organization={organization} label="Connect again" at={settings.url} />
                    ) : (
                        <button type="button" onClick={() => void connect()} className={strong}>
                            Connect again
                            <span className="sr-only"> {name}</span>
                        </button>
                    ))}
                {problem && !github && straight && (
                    <button type="button" onClick={() => open(provider, row)} className={plain}>
                        Another way
                        <span className="sr-only"> to connect {name}</span>
                    </button>
                )}
                {settings.manage_url && (
                    <a href={settings.manage_url} className={plain}>
                        Change repositories
                    </a>
                )}
                {!problem && !github && (
                    <button type="button" onClick={() => open(provider, row)} className={plain}>
                        <Icon name="edit" />
                        Change
                        <span className="sr-only"> {name}</span>
                    </button>
                )}
                {github && (
                    <button type="button" onClick={() => open('github', row)} className={plain}>
                        <Icon name="key" />
                        {byApp ? 'Use a token instead' : 'Change the token'}
                    </button>
                )}
                {row.has_token && (
                    <button
                        type="button"
                        onClick={() => router.post(`/integrations/${row.id}/check`, {}, { preserveScroll: true })}
                        className={plain}
                    >
                        <Icon name="retry" />
                        Check now
                        <span className="sr-only"> {name}</span>
                    </button>
                )}
                {settings.checked_at && (
                    <span className="text-xs text-muted">Last checked {ago(settings.checked_at)}</span>
                )}
                <span className="sm:ml-auto">
                    <Disconnect row={row} beside={beside} />
                </span>
            </div>
            {github && !byApp && !problem && (
                <details className="mt-4 text-sm">
                    <summary className="cursor-pointer text-sign">Connect GitHub without a token</summary>
                    <div className="mt-3">
                        <Connect organization={organization} label="Connect GitHub" at={settings.url} />
                    </div>
                </details>
            )}
        </li>
    );
}
