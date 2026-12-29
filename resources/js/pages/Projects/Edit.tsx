import { Form, Link, router } from '@inertiajs/react';

import Layout from '../../components/Layout';
import { Icon } from '../../components/icons';
import type { Account } from '../../components/integrations/accounts';
import { Logo } from '../../components/logos';
import { hostNames } from '../../components/map/LoopScene';
import BringBack from '../../components/projects/BringBack';
import { type Build, Field, ImageField, input } from '../../components/projects/fields';
import type { Hears, Listed } from '../../components/projects/hears';
import Signals from '../../components/projects/Signals';
import ThroughAccount from '../../components/projects/ThroughAccount';
import WhoSees, { type Sees } from '../../components/projects/WhoSees';
import type { Project } from '../../types';

interface Props {
    project: Project;
    /** Those connected on its code host. */
    accounts: Account[];
    mayChooseAccount: boolean;
    /** Why only whoever runs Tollgate changes it, where that is so. */
    refusal: string | null;
    build: Build | null;
    sees: Sees;
    signals: Hears;
    /** What a service lists for the project to hear from, read once someone wants to choose. */
    offered?: Listed;
}

export default function Edit({ project, accounts, mayChooseAccount, refusal, build, sees, signals, offered }: Props) {
    const removed = project.removed_at !== null;
    return (
        <Layout title={project.name}>
            <p className="text-sm text-muted">
                <Link href="/projects" className="hover:underline">
                    Projects
                </Link>{' '}
                / {project.name}
            </p>
            <h1 className="mt-1 text-2xl font-semibold break-words">{project.name}</h1>
            <p className="mt-1 mb-6 flex items-center gap-2 text-sm text-muted">
                {project.code_host === 'local' ? (
                    <Icon name="folder" className="size-4 shrink-0" />
                ) : (
                    <Logo service={project.code_host} name={hostNames[project.code_host]} bare size="size-4" />
                )}
                <span className="min-w-0 [overflow-wrap:anywhere]">{project.repo}</span>
            </p>

            <div className="max-w-2xl space-y-6">
                {removed ? (
                    <section className="rounded-xl border border-rule bg-white p-5 shadow-sm">
                        <h2 className="font-semibold">This project is removed</h2>
                        <p className="mt-1 mb-4 text-sm text-muted">
                            Nothing starts in it. Its runs, rules and records are still here, and it comes back as it
                            was.
                        </p>
                        <BringBack project={project} />
                    </section>
                ) : (
                    <>
                        <section className="rounded-xl border border-rule bg-white p-5 shadow-sm">
                            <h2 className="font-semibold">How its runs work</h2>
                            <p className="mb-4 text-sm text-muted">
                                Changes apply to the next runs. One under way keeps the image it started with.
                            </p>
                            {refusal ? (
                                <>
                                    <Facts project={project} />
                                    <p className="mt-4 flex items-start gap-2 rounded-lg bg-tint/60 p-3 text-sm">
                                        <Icon name="lock" className="mt-0.5 size-4 shrink-0 text-sign" />
                                        <Commands text={refusal} />
                                    </p>
                                </>
                            ) : (
                                <Settings key={project.image} project={project} build={build} />
                            )}
                        </section>
                        <ThroughAccount project={project} accounts={accounts} mayChoose={mayChooseAccount} />
                        {/* Whoever may choose an account there may choose what is heard from it. */}
                        {mayChooseAccount && <Signals project={project} hears={signals} listed={offered} />}
                        {/* With one person there is nobody to keep it from. */}
                        {(sees.people.length > 1 || sees.limited) && (
                            <WhoSees key={JSON.stringify(sees)} project={project} sees={sees} />
                        )}
                        <section className="rounded-xl border border-rule bg-white p-5 shadow-sm">
                            <h2 className="font-semibold">Remove this project</h2>
                            <p className="mt-1 mb-4 text-sm text-muted">
                                Nothing starts in it any more, and it leaves your lists. Its runs, rules and records
                                stay, your repository isn&apos;t touched, and you can bring it back.
                            </p>
                            <button
                                type="button"
                                onClick={() => router.delete(`/projects/${project.id}`)}
                                className="flex min-h-10 items-center gap-2 rounded-lg border border-stop/40 px-4 text-sm font-medium text-stop hover:bg-stop/5"
                            >
                                <Icon name="trash" />
                                Remove project
                            </button>
                        </section>
                    </>
                )}
            </div>
        </Layout>
    );
}

function Facts({ project }: { project: Project }) {
    const facts = [
        ['Branch runs start from', project.default_branch],
        ['The Docker image it runs in', project.image],
    ];
    return (
        <dl className="space-y-3 text-sm">
            {facts.map(([name, value]) => (
                <div key={name}>
                    <dt className="text-muted">{name}</dt>
                    <dd className="font-mono [overflow-wrap:anywhere]">{value}</dd>
                </div>
            ))}
        </dl>
    );
}

/** Text with its commands, which stand between backticks, set as code. */
function Commands({ text }: { text: string }) {
    return (
        <span>
            {text.split('`').map((part, index) =>
                index % 2 === 1 ? (
                    <code key={index} className="font-mono text-xs">
                        {part}
                    </code>
                ) : (
                    part
                ),
            )}
        </span>
    );
}

function Settings({ project, build }: { project: Project; build: Build | null }) {
    return (
        <Form action={`/projects/${project.id}`} method="put" options={{ preserveScroll: true }} className="space-y-4">
            {({ errors, processing }) => (
                <>
                    <div className="grid gap-4 sm:grid-cols-2">
                        <Field name="name" label="Name" error={errors.name}>
                            <input
                                id="name"
                                name="name"
                                required
                                maxLength={100}
                                defaultValue={project.name}
                                className={`${input} text-sm`}
                            />
                        </Field>
                        <Field name="branch" label="Branch runs start from" error={errors.branch}>
                            <input
                                id="branch"
                                name="branch"
                                required
                                defaultValue={project.default_branch}
                                className={`${input} font-mono text-sm`}
                            />
                        </Field>
                    </div>
                    <ImageField given={project.image} build={build} error={errors.image} />
                    <button
                        type="submit"
                        disabled={processing}
                        className="flex min-h-10 items-center gap-2 rounded-lg bg-sign px-5 text-sm font-medium text-white shadow-sm hover:bg-sign-deep disabled:opacity-60"
                    >
                        <Icon name="check" />
                        Save
                    </button>
                </>
            )}
        </Form>
    );
}
