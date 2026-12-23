import { Form, Link } from '@inertiajs/react';

import type { Project } from '../../types';
import { type Account, codeHostNames } from '../integrations/accounts';
import { Icon } from '../icons';
import { Logo } from '../logos';

/** The account a project's code goes through on its code host, and a way to choose another. */
export default function ThroughAccount({
    project,
    accounts,
    mayChoose,
}: {
    project: Project;
    /** Those connected on its code host. */
    accounts: Account[];
    mayChoose: boolean;
}) {
    if (project.code_host === 'local') return null;
    const host = codeHostNames[project.code_host];
    const current = accounts.find((account) => account.id === project.integration_id);
    return (
        <section
            className={`rounded-xl border bg-white p-5 shadow-sm ${current ? 'border-rule' : 'border-l-8 border-stop'}`}
        >
            <h2 className="font-semibold">The {host} account it uses</h2>
            <p className="mt-1 mb-4 text-sm text-muted">
                Tollgate reads its code and delivers its approved changes as this account, and as no other.
            </p>
            {!current && (
                <p role="alert" className="mb-4 flex items-start gap-2 text-sm text-stop">
                    <Icon name="unplug" className="mt-0.5 size-4 shrink-0" />
                    <span>
                        It has none, so no run starts in it.{' '}
                        {accounts.length === 0 && mayChoose && (
                            <Link href="/integrations" className="underline">
                                Connect {host}
                            </Link>
                        )}
                    </span>
                </p>
            )}
            {mayChoose && accounts.length > 0 ? (
                <Form
                    key={project.integration_id}
                    action={`/projects/${project.id}/account`}
                    method="put"
                    options={{ preserveScroll: true }}
                >
                    {({ errors, processing, isDirty }) => (
                        <>
                            <fieldset className="grid gap-2 sm:grid-cols-2">
                                <legend className="sr-only">The account</legend>
                                {accounts.map(({ id, account }) => (
                                    <label
                                        key={id}
                                        className="flex cursor-pointer items-center gap-3 rounded-lg border border-rule p-3 text-sm hover:bg-paper has-checked:border-sign has-checked:bg-tint"
                                    >
                                        <input
                                            type="radio"
                                            name="integration_id"
                                            value={id}
                                            required
                                            defaultChecked={id === current?.id}
                                            className="accent-sign"
                                        />
                                        <Logo service={project.code_host} name="" bare size="size-5" />
                                        <span className="min-w-0 flex-1 truncate font-medium">
                                            {account ?? `${host} account ${id}`}
                                        </span>
                                        {id === current?.id && <span className="text-xs text-muted">Now</span>}
                                    </label>
                                ))}
                            </fieldset>
                            {errors.integration_id && (
                                <p role="alert" className="mt-3 text-sm text-stop">
                                    {errors.integration_id}
                                </p>
                            )}
                            <div className="mt-4 flex flex-wrap items-center gap-x-5 gap-y-3">
                                <button
                                    type="submit"
                                    disabled={processing || !isDirty}
                                    className="flex min-h-10 items-center gap-2 rounded-lg bg-sign px-4 text-sm font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                                >
                                    {processing ? `Asking ${host}…` : 'Use this account'}
                                </button>
                                <Link href="/integrations" className="text-sm text-sign hover:underline">
                                    Connect another account
                                </Link>
                            </div>
                        </>
                    )}
                </Form>
            ) : (
                current && (
                    <p className="flex items-center gap-2 text-sm font-medium">
                        <Logo service={project.code_host} name="" bare size="size-5" />
                        {current.account ?? host}
                    </p>
                )
            )}
        </section>
    );
}
