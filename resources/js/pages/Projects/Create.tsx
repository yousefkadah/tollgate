import { Form, Link, router, usePage } from '@inertiajs/react';
import { type FormEvent, type ReactNode, useEffect, useState } from 'react';

import CommandBox from '../../components/CommandBox';
import Layout from '../../components/Layout';
import DraftNote from '../../components/helper/DraftNote';
import { useDraft } from '../../components/helper/store';
import { Icon, type IconName } from '../../components/icons';
import { Logo } from '../../components/logos';
import type { Organization } from '../../types';

type Host = 'local' | 'github' | 'gitlab' | 'azure_devops' | 'bitbucket';

/** What Tollgate read in the folder, as a start for the form. */
interface Found {
    folder: string;
    name: string;
    branch: string;
    stack: string | null;
    image: string | null;
    check: string | null;
    /** An image with the project's packages: its name, and the command that builds it. */
    build: { image: string; command: string } | null;
    protected: string[];
    files: number;
}

interface Props {
    organization: Organization;
    /** Whether folders on this computer may be used: only while no one else has an account here. */
    folders: boolean;
    folder: string | null;
    found: Found | null;
    problem: string | null;
    /** The code hosts connected on the Integrations page. */
    hosts: Host[];
    /** The GitHub repositories Tollgate may use, read once GitHub is picked. */
    repositories?: { name: string; branch: string }[];
}

const hostNames: Record<Host, { name: string; example: string }> = {
    local: { name: 'This computer', example: '~/code/my-app' },
    github: { name: 'GitHub', example: 'owner/name' },
    gitlab: { name: 'GitLab', example: 'group/project' },
    azure_devops: { name: 'Azure DevOps', example: 'project/repository' },
    bitbucket: { name: 'Bitbucket', example: 'workspace/repository' },
};

const stackNames: Record<string, string> = {
    rust: 'Rust',
    go: 'Go',
    php: 'PHP',
    ruby: 'Ruby',
    python: 'Python',
    node: 'Node.js',
    make: 'Make',
};

const input = 'w-full rounded-lg border border-rule px-3 py-2 focus:border-sign';

/** One numbered part of the form, joined to the next by a line. */
function Step({
    number,
    title,
    note,
    done = false,
    last = false,
    children,
}: {
    number: number;
    title: string;
    note: string;
    done?: boolean;
    last?: boolean;
    children: ReactNode;
}) {
    return (
        <section className="relative grid gap-x-4 sm:grid-cols-[2.5rem_1fr]">
            {!last && (
                <span
                    aria-hidden="true"
                    className={`absolute top-10 bottom-0 left-5 hidden w-0.5 -translate-x-1/2 sm:block ${done ? 'bg-sign' : 'bg-rule'}`}
                />
            )}
            <span
                aria-hidden="true"
                className={`hidden size-10 items-center justify-center rounded-full font-semibold sm:flex ${done ? 'bg-sign text-white' : 'border-2 border-sign bg-white text-sign'}`}
            >
                {done ? <Icon name="check" className="size-5" /> : number}
            </span>
            <div className="mb-6 min-w-0 rounded-xl border border-rule bg-white p-5 shadow-sm">
                <h2 className="font-semibold">{title}</h2>
                <p className="mb-4 text-sm text-muted">{note}</p>
                {children}
            </div>
        </section>
    );
}

function Field({
    name,
    label,
    hint,
    error,
    children,
}: {
    name: string;
    label: string;
    hint?: ReactNode;
    error?: string;
    children: ReactNode;
}) {
    return (
        <div>
            <label htmlFor={name} className="mb-1 block text-sm font-medium">
                {label}
            </label>
            {children}
            {error && <p className="mt-1 text-sm text-stop">{error}</p>}
            {hint && <p className="mt-1 text-xs text-muted">{hint}</p>}
        </div>
    );
}

/** The image, with how to build one that has the project's packages: the sandbox can't download any. */
function ImageField({ found, asked, error }: { found: Found | null; asked?: string; error?: string }) {
    const [image, setImage] = useState(asked ?? found?.image ?? '');
    const build = found?.build;
    return (
        <>
            <Field
                name="image"
                label="The Docker image it runs in"
                error={error}
                hint="Tollgate pins it to the version it has now, so every run uses the same one."
            >
                <input
                    id="image"
                    name="image"
                    required
                    placeholder="node:24-bookworm-slim"
                    value={image}
                    onChange={(event) => setImage(event.target.value)}
                    className={`${input} font-mono text-sm`}
                />
            </Field>
            <div className="rounded-lg bg-amber/10 p-4 text-sm ring-1 ring-amber/50">
                <p className="flex items-start gap-2">
                    <Icon name="warning" className="mt-0.5 size-4 shrink-0" />
                    <span>
                        <span className="font-medium">Does the command need installed packages?</span> The sandbox
                        can&apos;t download them, so they must be in the image.{' '}
                        {build ? 'Build one that has them:' : 'Build one that has them, and name it here.'}
                    </span>
                </p>
                {build && (
                    <div className="mt-3 space-y-3">
                        <CommandBox command={build.command} />
                        {image === build.image ? (
                            <p className="flex items-center gap-1.5 font-medium text-sign">
                                <Icon name="check" className="size-4" />
                                Checks will run in {build.image}. Build it before you add the project.
                            </p>
                        ) : (
                            <button
                                type="button"
                                onClick={() => setImage(build.image)}
                                className="rounded-lg border border-rule bg-white px-3 py-1.5 font-medium text-sign hover:border-sign"
                            >
                                Use this image
                            </button>
                        )}
                    </div>
                )}
            </div>
        </>
    );
}

function Tile({ icon, label, value }: { icon: IconName; label: string; value: string }) {
    return (
        <li className="flex min-w-0 items-center gap-2.5 rounded-lg bg-tint/60 px-3 py-2">
            <Icon name={icon} className="size-4 shrink-0 text-sign" />
            <span className="min-w-0">
                <span className="block text-xs text-muted">{label}</span>
                <span className="block truncate text-sm font-medium">{value}</span>
            </span>
        </li>
    );
}

export default function Create({ organization, folders, folder, found, problem, hosts, repositories }: Props) {
    const { url } = usePage();
    const choices: Host[] = [...(folders ? (['local'] as const) : []), ...hosts];
    const draft = useDraft('project')?.fields;
    const asked = draft?.host ?? new URLSearchParams(url.split('?')[1]).get('host');
    const [host, setHost] = useState<Host | undefined>(choices.find((choice) => choice === asked) ?? choices[0]);
    const [picked, setPicked] = useState<{ name: string; branch: string } | null>(null);
    const listed = repositories !== undefined;
    useEffect(() => {
        if (host === 'github' && !listed) router.reload({ only: ['repositories'] });
    }, [host, listed]);
    const [path, setPath] = useState(folder ?? draft?.folder ?? '');
    const [looking, setLooking] = useState(false);
    const base = `/organizations/${organization.id}/projects`;
    const local = host === 'local';
    const ready = local ? found !== null : host !== undefined;
    const drafted = draft?.host === host ? draft : undefined;
    // What the helper asks for comes on top of the paths Tollgate found worth protecting.
    const guarded = [
        ...new Set([
            ...(local ? (found?.protected ?? []) : ['tests/**', '.github/**']),
            ...(drafted?.protected?.split('\n') ?? []),
        ]),
    ];

    const pick = (name: string) => setPicked(repositories?.find((repository) => repository.name === name) ?? null);

    const look = (event: FormEvent) => {
        event.preventDefault();
        router.get(
            `${base}/create`,
            { folder: path },
            {
                preserveScroll: true,
                preserveState: true,
                onStart: () => setLooking(true),
                onFinish: () => setLooking(false),
            },
        );
    };

    return (
        <Layout title="Add a project">
            <p className="text-sm text-muted">
                <Link href="/runs" className="hover:underline">
                    Runs
                </Link>{' '}
                / add a project
            </p>
            <h1 className="mt-1 text-2xl font-semibold">Add a project</h1>
            <p className="mt-1 mb-6 max-w-2xl text-sm text-muted">
                A project is a repository agents may work on, the check every change must pass, and what no agent may
                touch.
            </p>

            {draft && (
                <DraftNote
                    next={
                        ready
                            ? 'Check each part, then press Add the project.'
                            : 'Give the folder and press Look inside, and the rest fills in.'
                    }
                />
            )}
            <Step
                number={1}
                title="Where is it?"
                note="Tollgate works from what is committed, never from your working copy."
                done={ready}
                last={!ready}
            >
                {choices.length === 0 ? (
                    <p className="text-sm">
                        Other people have accounts on this Tollgate, so folders on its computer can&apos;t be added
                        here.{' '}
                        <Link href="/integrations" className="text-sign hover:underline">
                            Connect a code host
                        </Link>{' '}
                        first.
                    </p>
                ) : (
                    <div className="mb-4 flex flex-wrap gap-2" role="group" aria-label="Where the repository is">
                        {choices.map((choice) => (
                            <button
                                key={choice}
                                type="button"
                                aria-pressed={host === choice}
                                onClick={() => setHost(choice)}
                                className={`flex items-center gap-2 rounded-lg border px-3 py-2 text-sm ${
                                    host === choice
                                        ? 'border-sign bg-tint font-medium text-sign'
                                        : 'border-rule hover:bg-paper'
                                }`}
                            >
                                {choice === 'local' ? (
                                    <Icon name="folder" />
                                ) : (
                                    <Logo service={choice} name={hostNames[choice].name} bare size="size-4" />
                                )}
                                {hostNames[choice].name}
                            </button>
                        ))}
                        {hosts.length === 0 && (
                            <Link
                                href="/integrations"
                                className="flex items-center gap-2 rounded-lg border border-dashed border-rule px-3 py-2 text-sm text-muted hover:border-sign hover:text-sign"
                            >
                                <Icon name="integrations" />
                                Connect GitHub or another host
                            </Link>
                        )}
                    </div>
                )}
                {local && (
                    <form onSubmit={look}>
                        <label htmlFor="folder" className="mb-1 block text-sm font-medium">
                            Folder
                        </label>
                        <div className="flex flex-wrap gap-2">
                            <input
                                id="folder"
                                value={path}
                                onChange={(event) => setPath(event.target.value)}
                                placeholder={hostNames.local.example}
                                required
                                spellCheck={false}
                                className="min-w-0 flex-1 basis-60 rounded-lg border border-rule px-3 py-2 font-mono text-sm focus:border-sign"
                            />
                            <button
                                type="submit"
                                disabled={looking}
                                className="flex items-center gap-1.5 rounded-lg bg-sign px-4 py-2 text-sm font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                            >
                                <Icon name="analyze" />
                                {looking ? 'Looking…' : 'Look inside'}
                            </button>
                        </div>
                        {problem && <p className="mt-2 text-sm text-stop">{problem}</p>}
                        {found && (
                            <ul className="mt-4 grid grid-cols-2 gap-2 lg:grid-cols-4" aria-label="What is there">
                                <Tile icon="folder" label="Repository" value={found.name} />
                                <Tile icon="branch" label="Branch" value={found.branch} />
                                <Tile icon="commit" label="Files" value={found.files.toLocaleString()} />
                                <Tile
                                    icon="build"
                                    label="Written with"
                                    value={found.stack ? (stackNames[found.stack] ?? found.stack) : 'Not recognized'}
                                />
                            </ul>
                        )}
                    </form>
                )}
            </Step>

            {ready && host && (
                // Another folder or host starts the form over with what was found there.
                <Form
                    key={`${host}:${found?.folder}:${drafted ? 'drafted' : ''}`}
                    action={base}
                    method="post"
                    options={{ preserveScroll: 'errors' }}
                >
                    {({ errors, processing }) => (
                        <>
                            <input type="hidden" name="host" value={host} />
                            {local && <input type="hidden" name="repo" value={found?.folder ?? ''} />}
                            <Step
                                number={2}
                                title="What must every change pass?"
                                note="Tollgate runs this itself on each change, in a fresh sandbox with no internet."
                            >
                                <div className="space-y-4">
                                    {!local && (
                                        <Field name="repo" label="Repository" error={errors.repo}>
                                            <input
                                                id="repo"
                                                name="repo"
                                                required
                                                list={host === 'github' ? 'repositories' : undefined}
                                                placeholder={hostNames[host].example}
                                                defaultValue={drafted?.repo}
                                                onChange={(event) => pick(event.target.value)}
                                                className={`${input} font-mono text-sm`}
                                            />
                                            {host === 'github' && (
                                                <>
                                                    <datalist id="repositories">
                                                        {repositories?.map((repository) => (
                                                            <option key={repository.name} value={repository.name} />
                                                        ))}
                                                    </datalist>
                                                    <p className="mt-1 text-xs text-muted">
                                                        {!listed
                                                            ? 'Asking GitHub for your repositories…'
                                                            : repositories.length > 0
                                                              ? `Pick one of ${repositories.length}, or type its path.`
                                                              : 'Type its path. GitHub listed none for Tollgate.'}
                                                    </p>
                                                </>
                                            )}
                                        </Field>
                                    )}
                                    <div className="grid gap-4 sm:grid-cols-2">
                                        <Field name="name" label="Name" error={errors.name}>
                                            <input
                                                key={picked?.name}
                                                id="name"
                                                name="name"
                                                required
                                                maxLength={100}
                                                defaultValue={
                                                    picked?.name.split('/')[1] ??
                                                    drafted?.name ??
                                                    (local ? found?.name : '')
                                                }
                                                className={input}
                                            />
                                        </Field>
                                        <Field name="branch" label="Branch runs start from" error={errors.branch}>
                                            <input
                                                key={picked?.name}
                                                id="branch"
                                                name="branch"
                                                required
                                                defaultValue={
                                                    picked?.branch ??
                                                    drafted?.branch ??
                                                    ((local && found?.branch) || 'main')
                                                }
                                                className={`${input} font-mono text-sm`}
                                            />
                                        </Field>
                                    </div>
                                    <Field name="check" label="The command that checks a change" error={errors.check}>
                                        <input
                                            id="check"
                                            name="check"
                                            required
                                            placeholder="npm test"
                                            defaultValue={drafted?.check ?? ((local && found?.check) || '')}
                                            className={`${input} font-mono text-sm`}
                                        />
                                    </Field>
                                    <ImageField
                                        found={local ? found : null}
                                        asked={drafted?.image}
                                        error={errors.image}
                                    />
                                </div>
                            </Step>
                            <Step
                                number={3}
                                title="What may no agent touch?"
                                note="One pattern per line. An agent that could edit the tests could make anything pass."
                                last
                            >
                                <Field name="protected" label="Protected paths" error={errors.protected}>
                                    <textarea
                                        id="protected"
                                        name="protected"
                                        rows={Math.max(3, guarded.length + 1)}
                                        defaultValue={guarded.join('\n')}
                                        spellCheck={false}
                                        className={`${input} font-mono text-sm`}
                                    />
                                </Field>
                                <div className="mt-5 flex flex-wrap items-center gap-4">
                                    <button
                                        type="submit"
                                        disabled={processing}
                                        className="flex items-center gap-2 rounded-lg bg-sign px-5 py-2.5 font-medium text-white shadow-sm hover:bg-sign-deep disabled:opacity-60"
                                    >
                                        <Icon name="plus" />
                                        {processing ? 'Pinning the image…' : 'Add the project'}
                                    </button>
                                    <p className="min-w-0 flex-1 basis-60 text-xs text-muted">
                                        Its rules go in force right away, marked as approved by you alone. You can
                                        change them on the Rules page.
                                    </p>
                                </div>
                                {errors.host && <p className="mt-2 text-sm text-stop">{errors.host}</p>}
                                {local && errors.repo && <p className="mt-2 text-sm text-stop">{errors.repo}</p>}
                            </Step>
                        </>
                    )}
                </Form>
            )}
        </Layout>
    );
}
