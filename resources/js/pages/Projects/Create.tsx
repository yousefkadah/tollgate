import { Form, Link, router, usePage } from '@inertiajs/react';
import { type FormEvent, type ReactNode, useEffect, useState } from 'react';

import Layout from '../../components/Layout';
import DraftNote from '../../components/helper/DraftNote';
import { useDraft } from '../../components/helper/store';
import { Icon, type IconName } from '../../components/icons';
import { type Account, called } from '../../components/integrations/accounts';
import { Logo } from '../../components/logos';
import { FillsItIn } from '../../components/projects/LetClaude';
import { type Build, Field, ImageField, input } from '../../components/projects/fields';
import type { Organization } from '../../types';

type Host = 'local' | 'github' | 'gitlab' | 'azure_devops' | 'bitbucket';

/** What Tollgate read in the repository, as a start for the form. */
interface Found {
    /** Its folder on this computer, or its path on GitHub. */
    repo: string;
    name: string;
    branch: string;
    stack: string | null;
    image: string | null;
    check: string | null;
    /** An image with the project's packages: its name, and the command that builds it. */
    build: Build | null;
    protected: string[];
    files: number;
    /** Whether that is all of them. */
    complete: boolean;
}

interface Props {
    organization: Organization;
    /** Whether folders on this computer may be used: only while no one else has an account here. */
    folders: boolean;
    /** What `found` or `unread` is about: a folder, or else a repository on `host`. */
    folder: string | null;
    repository: string | null;
    host: Host;
    /** The account that read it, once one did. */
    integration_id: number | null;
    found: Found | null;
    /** Why it couldn't be read. */
    unread: string | null;
    /** What Claude Code prepared for it already, and whether that is ready to add. */
    prepared: { name: string; ready: boolean } | null;
    /** Whether the person's own Claude Code can fill the form in, and why not. */
    claude: { may: boolean; why_not: string | null; allowed: boolean };
    /** The accounts connected on the Integrations page. */
    accounts: Account[];
    /** The repositories Tollgate may use on an account, read once it is picked. */
    offered?: { host: Host; integration_id: number | null; repositories: { name: string; branch: string }[] };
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
    flutter: 'Flutter',
};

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

export default function Create({
    organization,
    folders,
    folder,
    repository,
    found: read,
    unread,
    prepared,
    claude,
    accounts,
    host: about,
    integration_id: answeredBy,
    offered,
}: Props) {
    const { url } = usePage();
    const choices: { host: Host; account?: Account }[] = [
        ...(folders ? [{ host: 'local' as const }] : []),
        ...accounts.map((account) => ({ host: account.host, account })),
    ];
    const draft = useDraft('project')?.fields;
    const asked = draft?.host ?? new URLSearchParams(url.split('?')[1]).get('host');
    const there = choices.filter((choice) => choice.host === asked);
    const [chosen, setChosen] = useState(
        there.find(({ account }) => account && account.id === answeredBy) ??
            there.find(({ account }) => account?.account && account.account === draft?.account) ??
            there[0] ??
            choices[0],
    );
    const host = chosen?.host;
    const through = chosen?.account?.id;
    const local = host === 'local';
    const repositories = offered && offered.integration_id === through ? offered.repositories : undefined;
    const listed = repositories !== undefined;
    useEffect(() => {
        if (through !== undefined && !listed) {
            router.reload({ only: ['offered'], data: { host, integration_id: through } });
        }
    }, [host, through, listed]);
    const [path, setPath] = useState(folder ?? draft?.folder ?? '');
    const [name, setName] = useState(repository ?? (draft?.host === 'local' ? undefined : draft?.repo) ?? '');
    const [looking, setLooking] = useState(false);
    const base = `/organizations/${organization.id}/projects`;
    // The answer may be about another place, from before the person switched.
    const answered = local
        ? folder !== null
        : folder === null && repository !== null && about === host && (answeredBy ?? through) === through;
    const found = answered ? read : null;
    const ready = found !== null;
    const drafted = draft?.host === host ? draft : undefined;
    // What the helper asks for comes on top of the paths Tollgate found worth protecting.
    const guarded = [...new Set([...(found?.protected ?? []), ...(drafted?.protected?.split('\n') ?? [])])];
    // Whoever chose to fill the form in did so for this repository, not for the next one.
    const place = `${host}:${through}:${found?.repo}`;
    const [byHand, setByHand] = useState<string>();
    const form = byHand === place || !!drafted || (!claude.may && !prepared);

    const look = (what: { folder: string } | { repository: string }) =>
        router.get(`${base}/create`, 'folder' in what ? what : { host, integration_id: through, ...what }, {
            only: ['folder', 'repository', 'host', 'integration_id', 'found', 'unread', 'prepared', 'claude'],
            preserveScroll: true,
            preserveState: true,
            onStart: () => setLooking(true),
            onFinish: () => setLooking(false),
        });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        if (host) look(local ? { folder: path } : { repository: name });
    };
    const type = (value: string) => {
        if (local) return setPath(value);
        setName(value);
        // Picked from the list, so there is nothing left to type.
        if (host && repositories?.some((listed) => listed.name === value)) look({ repository: value });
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
                {folders && (
                    <>
                        {' '}
                        Have several?{' '}
                        <Link href="/projects#prepare" className="text-sign hover:underline">
                            Let your Claude Code prepare them all at once
                        </Link>
                        .
                    </>
                )}
            </p>

            {draft && (
                <DraftNote
                    next={
                        ready
                            ? 'Check each part, then press Add the project.'
                            : 'Check where it is and press Look inside, and the rest fills in.'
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
                        {choices.map((choice) => {
                            const pressed = choice.host === host && choice.account?.id === through;
                            return (
                                <button
                                    key={choice.account?.id ?? choice.host}
                                    type="button"
                                    aria-pressed={pressed}
                                    onClick={() => {
                                        // Nobody read it yet, so another account of the same host may.
                                        if (choice.host !== host || found) setName('');
                                        setChosen(choice);
                                    }}
                                    className={`flex items-center gap-2 rounded-lg border px-3 py-2 text-sm ${
                                        pressed
                                            ? 'border-sign bg-tint font-medium text-sign'
                                            : 'border-rule hover:bg-paper'
                                    }`}
                                >
                                    {choice.account ? (
                                        <Logo service={choice.host} name="" bare size="size-4" />
                                    ) : (
                                        <Icon name="folder" />
                                    )}
                                    {choice.account ? called(choice.account, accounts) : hostNames.local.name}
                                </button>
                            );
                        })}
                        <Link
                            href="/integrations"
                            className="flex items-center gap-2 rounded-lg border border-dashed border-rule px-3 py-2 text-sm text-muted hover:border-sign hover:text-sign"
                        >
                            <Icon name={accounts.length === 0 ? 'integrations' : 'plus'} />
                            {accounts.length === 0 ? 'Connect GitHub or another host' : 'Another account'}
                        </Link>
                    </div>
                )}
                {host && (
                    <form onSubmit={submit}>
                        <label htmlFor="where" className="mb-1 block text-sm font-medium">
                            {local ? 'Folder' : 'Repository'}
                        </label>
                        <div className="flex flex-wrap gap-2">
                            <input
                                id="where"
                                value={local ? path : name}
                                onChange={(event) => type(event.target.value)}
                                list={local ? undefined : 'repositories'}
                                placeholder={hostNames[host].example}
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
                        {!local && (
                            <>
                                <datalist id="repositories">
                                    {repositories?.map((repository) => (
                                        <option key={repository.name} value={repository.name} />
                                    ))}
                                </datalist>
                                <p className="mt-1 text-xs text-muted">
                                    {!listed
                                        ? `Asking ${hostNames[host].name} for your repositories…`
                                        : repositories.length > 0
                                          ? `Pick one of ${repositories.length}, or type its path.`
                                          : `Type its path. ${hostNames[host].name} listed none for Tollgate.`}
                                </p>
                            </>
                        )}
                        {answered && unread && (
                            <p role="alert" className="mt-2 text-sm text-stop">
                                {unread}
                            </p>
                        )}
                        {found && (
                            <ul className="mt-4 grid grid-cols-2 gap-2 lg:grid-cols-4" aria-label="What is there">
                                <Tile icon="folder" label="Repository" value={found.name} />
                                <Tile icon="branch" label="Branch" value={found.branch} />
                                <Tile
                                    icon="commit"
                                    label="Files"
                                    value={`${found.files.toLocaleString()}${found.complete ? '' : '+'}`}
                                />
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

            {found && host && prepared && !form && (
                <Step
                    number={2}
                    title={`${prepared.name} is prepared already`}
                    note={
                        prepared.ready
                            ? 'Your Claude Code worked out its checks, and Tollgate tried them. Read them and add it.'
                            : 'Your Claude Code worked out its checks, but not all is well yet. The Projects page says what is missing.'
                    }
                    last
                >
                    <div className="flex flex-wrap items-center gap-x-4 gap-y-3">
                        <Link
                            href="/projects"
                            className="flex min-h-10 items-center gap-1.5 rounded-lg bg-sign px-4 text-sm font-medium text-white hover:bg-sign-deep"
                        >
                            <Icon name="arrow" />
                            {prepared.ready ? 'Read it and add it' : 'See what is missing'}
                        </Link>
                        <button
                            type="button"
                            onClick={() => setByHand(place)}
                            className="min-h-10 rounded-lg px-3 text-sm font-medium text-sign hover:bg-paper"
                        >
                            Fill it in yourself
                        </button>
                    </div>
                </Step>
            )}
            {found && host && !prepared && !form && (
                <Step
                    number={2}
                    title="How is a change to it checked?"
                    note="Your own Claude Code can find out. Tollgate then tries what it found, and you read it before anything is added."
                    last
                >
                    <FillsItIn
                        organization={organization.id}
                        sent={{ host, repo: found.repo, integration_id: through }}
                        known={found.check !== null}
                        self={() => setByHand(place)}
                    />
                </Step>
            )}
            {found && form && folders && !claude.may && claude.why_not && (
                <p className="mb-6 flex items-start gap-2 rounded-xl border border-rule bg-tint/60 p-4 text-sm sm:ml-14">
                    <Logo service="claude" name="Claude Code" bare size="size-5" />
                    <span className="min-w-0">
                        Your own Claude Code could fill this in for you. {claude.why_not}{' '}
                        {!claude.allowed && (
                            <Link href="/accounts" className="font-medium text-sign hover:underline">
                                Allow it
                            </Link>
                        )}
                    </span>
                </p>
            )}
            {found && host && form && (
                // Another folder or host starts the form over with what was found there.
                <Form
                    key={`${place}:${drafted ? 'drafted' : ''}`}
                    action={base}
                    method="post"
                    options={{ preserveScroll: 'errors' }}
                >
                    {({ errors, processing }) => (
                        <>
                            <input type="hidden" name="host" value={host} />
                            {through !== undefined && <input type="hidden" name="integration_id" value={through} />}
                            <input type="hidden" name="repo" value={found.repo} />
                            <Step
                                number={2}
                                title="What must every change pass?"
                                note={
                                    found.check
                                        ? 'Tollgate runs this itself on each change, in a fresh sandbox with no internet.'
                                        : 'Tollgate has no guess for this one. It runs the command itself on each change, in a fresh sandbox with no internet.'
                                }
                            >
                                <div className="space-y-4">
                                    <div className="grid gap-4 sm:grid-cols-2">
                                        <Field name="name" label="Name" error={errors.name}>
                                            <input
                                                id="name"
                                                name="name"
                                                required
                                                maxLength={100}
                                                defaultValue={drafted?.name ?? found?.name}
                                                className={input}
                                            />
                                        </Field>
                                        <Field name="branch" label="Branch runs start from" error={errors.branch}>
                                            <input
                                                id="branch"
                                                name="branch"
                                                required
                                                defaultValue={drafted?.branch ?? found?.branch ?? 'main'}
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
                                            defaultValue={drafted?.check ?? found?.check ?? ''}
                                            className={`${input} font-mono text-sm`}
                                        />
                                    </Field>
                                    <ImageField
                                        given={drafted?.image ?? found?.image ?? ''}
                                        build={found?.build ?? null}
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
                                {errors.repo && <p className="mt-2 text-sm text-stop">{errors.repo}</p>}
                            </Step>
                        </>
                    )}
                </Form>
            )}
        </Layout>
    );
}
