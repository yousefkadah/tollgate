import { type ReactNode, useState } from 'react';

import DraftNote from '../helper/DraftNote';
import { Icon } from '../icons';
import { Logo } from '../logos';
import { ProjectName } from '../projects/Mark';
import { together } from './accounts';
import { Connect, Profile } from './GitHubCard';
import { type IntegrationRow, type OnePress, services } from './services';
import { useConnect } from './useConnect';
import { canSignIn } from './ways';

const SHOWN = 3;

/** One account, and the projects whose code goes through it. */
function Lane({
    provider,
    name,
    fresh = false,
    children,
}: {
    provider: string;
    name: string;
    /** Whether it isn't connected yet. */
    fresh?: boolean;
    children: ReactNode;
}) {
    return (
        <li className="grid grid-cols-[9rem_2rem_1fr] items-center sm:grid-cols-[11rem_3rem_1fr]">
            <span
                className={`flex min-w-0 items-center gap-2 rounded-xl border bg-white p-2.5 text-sm font-medium ${fresh ? 'border-dashed border-live' : 'border-sign'}`}
            >
                <Logo service={provider} name="" bare size="size-5" />
                <span className="truncate">{name}</span>
            </span>
            <span
                aria-hidden="true"
                className={`border-t-2 ${fresh ? 'animate-pulse border-dashed border-live motion-reduce:animate-none' : 'border-sign'}`}
            />
            <span
                className={`flex min-h-11 min-w-0 flex-wrap items-center gap-x-3 gap-y-1.5 rounded-xl border bg-white px-3 py-2 text-xs ${fresh ? 'border-dashed border-live text-muted' : 'border-sign'}`}
            >
                {children}
            </span>
        </li>
    );
}

/** Connects one more account of a service, beside those that keep their projects. */
export default function AnotherAccount({
    provider,
    rows,
    organization,
    onePress,
    asked,
    at,
    open,
}: {
    provider: string;
    /** The accounts connected there. */
    rows: IntegrationRow[];
    organization: number;
    onePress: OnePress | undefined;
    /** Whether the setup helper led here. */
    asked: boolean;
    /** The GitHub server it filled in. */
    at?: string;
    open: (provider: string) => void;
}) {
    const [shown, setShown] = useState(asked);
    const { name } = services[provider];
    const { connect, straight, busy, error } = useConnect({ provider, organization, onePress, open });
    const named = rows.map((row) => row.account).filter((account) => account !== null);
    const those = named.length === rows.length ? together(named) : 'What is connected';
    const github = provider === 'github';
    if (!shown) {
        return (
            <li>
                <button
                    type="button"
                    aria-expanded={false}
                    onClick={() => setShown(true)}
                    className="flex w-full flex-wrap items-center gap-x-3 gap-y-1 rounded-2xl border border-dashed border-muted/50 px-5 py-3 text-left text-sm hover:border-solid hover:border-sign hover:bg-white"
                >
                    <span className="grid size-7 shrink-0 place-items-center rounded-full bg-tint text-sign">
                        <Icon name="plus" className="size-4" />
                    </span>
                    <span className="font-medium text-sign">Connect another {name} account</span>
                    <span className="text-xs text-muted">
                        For your company, or a client. {those} {rows.length > 1 ? 'stay' : 'stays'} connected.
                    </span>
                </button>
            </li>
        );
    }
    return (
        <li className="rounded-2xl border border-live bg-white p-5 shadow-sm">
            {asked && <DraftNote next={`Connect the other account, and allow it on ${name}.`} />}
            <div className="flex items-start justify-between gap-4">
                <div>
                    <h3 className="text-lg font-semibold">Connect another {name} account</h3>
                    <p className="mt-0.5 text-sm text-muted">
                        Each project uses its own account, so nobody has to switch.
                    </p>
                </div>
                <button
                    type="button"
                    onClick={() => setShown(false)}
                    className="rounded-lg p-2 text-muted hover:bg-paper hover:text-ink"
                >
                    <Icon name="close" className="size-5" />
                    <span className="sr-only">Close</span>
                </button>
            </div>
            <ul className="mt-4 space-y-2.5 rounded-xl bg-paper p-3 sm:p-4" aria-label="Which account carries what">
                {rows.map((row) => {
                    const code = row.uses.projects.filter((project) => project.for.includes('code'));
                    return (
                        <Lane key={row.id} provider={provider} name={row.account ?? 'Connected'}>
                            {code.slice(0, SHOWN).map((project) => (
                                <ProjectName key={project.id} id={project.id} name={project.name} />
                            ))}
                            {code.length > SHOWN && <span className="text-muted">and {code.length - SHOWN} more</span>}
                            {code.length === 0 && <span className="text-muted">No project yet</span>}
                        </Lane>
                    );
                })}
                <Lane provider={provider} name="The new one" fresh>
                    The projects you add from it
                </Lane>
            </ul>
            {!github && canSignIn(provider, onePress) && (
                <p className="mt-4 text-sm text-muted">
                    {name} connects the account this browser is logged in with there. For another login, switch to it
                    first.
                </p>
            )}
            <div className="mt-5 flex flex-wrap items-end justify-between gap-x-5 gap-y-3">
                {github ? (
                    <>
                        <Connect
                            organization={organization}
                            label="Connect the account"
                            at={at}
                            note={(there) => (
                                <p className="mb-4 flex gap-2.5 text-sm">
                                    <Icon name="people" className="mt-0.5 size-4 shrink-0 text-sign" />
                                    <span>
                                        GitHub connects the account{' '}
                                        <Profile at={there}>this browser is logged in with</Profile>. For another login,
                                        switch to it there first. For an organization you own, stay logged in and give
                                        its name below.
                                    </span>
                                </p>
                            )}
                        />
                        <button
                            type="button"
                            onClick={() => open(provider)}
                            className="text-sm text-muted hover:text-sign hover:underline"
                        >
                            Use a token instead
                        </button>
                    </>
                ) : (
                    <button
                        type="button"
                        onClick={() => void connect()}
                        disabled={busy}
                        className="inline-flex items-center gap-2 rounded-lg bg-sign px-5 py-2.5 font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                    >
                        {busy ? `Opening ${name}…` : 'Connect the account'}
                        {straight && !busy && <Icon name="arrow" className="size-4" />}
                    </button>
                )}
            </div>
            {error && (
                <p role="alert" className="mt-3 text-sm text-stop">
                    {error}
                </p>
            )}
        </li>
    );
}
