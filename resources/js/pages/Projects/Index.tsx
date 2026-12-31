import { Form, Link, router, usePoll } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import Layout from '../../components/Layout';
import { Icon } from '../../components/icons';
import { type Account, called } from '../../components/integrations/accounts';
import { Logo } from '../../components/logos';
import { hostNames } from '../../components/map/LoopScene';
import BringBack from '../../components/projects/BringBack';
import { type Look, Picture } from '../../components/projects/Picture';
import { Prepare, type Skill } from '../../components/projects/Prepare';
import { type Preparation, Preparing } from '../../components/projects/Preparing';
import { type Suggestion, Suggestions } from '../../components/projects/Suggested';
import type { ProjectUse } from '../../components/projects/columns';
import { ProjectMark } from '../../components/projects/Mark';
import { about } from '../../components/projects/choice';
import type { Project } from '../../types';

interface Owned {
    id: number;
    name: string;
    projects: Project[];
    removed: Project[];
    /** The accounts connected on code hosts. */
    accounts: Account[];
    uses: ProjectUse[];
    may_link: boolean;
    may_add: boolean;
    /** Projects their own Claude Code prepared, waiting to be read. */
    suggestions: Suggestion[];
    /** Those it works out now, and those it gave up on. */
    preparations: Preparation[];
    /** Whether one press sends it off. */
    claude: boolean;
}

const REFRESH_MS = 5000;

export default function Index({ organizations, skill }: { organizations: Owned[]; skill: Skill | null }) {
    // What Claude Code prepares arrives while the page is open.
    const { start, stop } = usePoll(REFRESH_MS, { only: ['organizations'] }, { autoStart: false });
    useEffect(() => {
        if (skill === 'ready') start();
        else stop();
        return stop;
    }, [skill, start, stop]);
    const empty = organizations.every(({ projects, suggestions }) => projects.length + suggestions.length === 0);
    const onePress = organizations.some(({ claude }) => claude);
    return (
        <Layout title="Projects">
            <h1 className="text-2xl font-semibold">Projects</h1>
            <p className="mt-1 mb-6 max-w-2xl text-sm text-muted">
                The repositories agents may work on, and what they use from each other. A change to one then shows which
                others it may touch, and starts the run that follows there with one click.
            </p>
            {skill && !onePress && <Prepare skill={skill} open={empty || skill === 'different'} onePress={false} />}
            {organizations.map((organization) => (
                <Organization
                    key={organization.id}
                    organization={organization}
                    named={organizations.length > 1}
                    skilled={skill === 'ready' || skill === 'different'}
                />
            ))}
            {skill && onePress && <Prepare skill={skill} open={skill === 'different'} onePress />}
        </Layout>
    );
}

function Organization({
    organization,
    named,
    skilled,
}: {
    organization: Owned;
    named: boolean;
    /** Whether their Claude Code knows the words that prepare projects. */
    skilled: boolean;
}) {
    const { id, name, projects, removed, accounts, uses, suggestions, preparations, claude } = organization;
    const { may_link: mayLink, may_add: mayAdd } = organization;
    const [chosen, setChosen] = useState<number | null>(null);
    const linked = new Set(uses.flatMap((use) => [use.project_id, use.used_project_id]));
    const together = projects.filter((project) => linked.has(project.id));
    const choose = (project: number) => setChosen(project === chosen ? null : project);
    return (
        <section className="mb-10" aria-label={name}>
            {preparations.length > 0 && <Preparing organization={id} preparations={preparations} />}
            {suggestions.length > 0 && (
                <Suggestions organization={id} suggestions={suggestions} claude={claude} skilled={skilled} />
            )}
            <div className="mb-3 flex flex-wrap items-center justify-between gap-3">
                <h2 className="text-lg font-medium">{named ? name : 'Your projects'}</h2>
                {mayAdd && (
                    <Link
                        href={`/organizations/${id}/projects/create`}
                        className="flex min-h-10 items-center gap-1.5 rounded-lg border border-rule bg-white px-3 text-sm hover:bg-paper"
                    >
                        <Icon name="plus" />
                        Add a project
                    </Link>
                )}
            </div>
            {together.length > 0 && (
                <Picture
                    items={together}
                    uses={uses}
                    chosen={chosen}
                    choose={choose}
                    card={(project, look) => <Card project={project} look={look} />}
                />
            )}
            {projects.length > 0 && (
                <ul
                    className={`divide-y divide-rule rounded-xl border border-rule bg-white shadow-sm ${together.length > 0 ? 'mt-4' : ''}`}
                >
                    {projects.map((project) => (
                        <Row key={project.id} project={project} accounts={accounts} mayChange={mayLink} />
                    ))}
                </ul>
            )}
            {projects.length === 0 && (
                <p className="rounded-xl border border-dashed border-rule bg-white p-8 text-center text-muted">
                    No projects yet.
                    {claude && ' Press Add a project and say where one is. Your Claude Code can fill in the rest.'}
                </p>
            )}
            {projects.length === 1 && (
                <p className="mt-3 text-sm text-muted">Add a second project to say how the two fit together.</p>
            )}
            {uses.length > 0 && <Links projects={projects} uses={uses} chosen={chosen} mayLink={mayLink} />}
            {mayLink && projects.length > 1 && <AddLink projects={projects} chosen={chosen} />}
            {removed.length > 0 && <Removed projects={removed} mayRestore={mayLink} />}
        </section>
    );
}

function HostIcon({ project }: { project: Project }) {
    return project.code_host === 'local' ? (
        <Icon name="folder" className="size-5 shrink-0 text-muted" />
    ) : (
        <Logo service={project.code_host} name={hostNames[project.code_host]} bare size="size-5" />
    );
}

/** One project: where it is, where its runs start and what they run in. */
function Row({ project, accounts, mayChange }: { project: Project; accounts: Account[]; mayChange: boolean }) {
    const [image, digest] = project.image.split('@');
    const account = accounts.find((one) => one.id === project.integration_id);
    // Worth a word only where the service has several.
    const through = account && accounts.some((one) => one.host === account.host && one.id !== account.id);
    return (
        <li className="flex items-center gap-3 px-4 py-3">
            <ProjectMark id={project.id} size="medium" />
            <div className="min-w-0 flex-1">
                <p className="flex items-center gap-2 font-medium">
                    <Link
                        href={about('/dashboard', project.id)}
                        title={`Everything in ${project.name}`}
                        className="min-w-0 break-words hover:text-sign hover:underline"
                    >
                        {project.name}
                    </Link>
                    <HostIcon project={project} />
                </p>
                <p className="truncate text-xs text-muted" title={project.repo}>
                    {project.repo}
                </p>
                <p className="mt-1.5 flex flex-wrap gap-1.5 text-xs">
                    {through && (
                        <span className="flex min-w-0 items-center gap-1 rounded-full bg-tint px-2 py-0.5">
                            <Icon name="people" className="size-3 shrink-0" />
                            <span className="truncate">{called(account, accounts)}</span>
                        </span>
                    )}
                    {project.code_host !== 'local' && !account && (
                        <span className="flex items-center gap-1 rounded-full bg-stop/10 px-2 py-0.5 text-stop">
                            <Icon name="unplug" className="size-3 shrink-0" />
                            No {hostNames[project.code_host]} account
                        </span>
                    )}
                    <span className="flex min-w-0 items-center gap-1 rounded-full bg-tint px-2 py-0.5">
                        <Icon name="branch" className="size-3 shrink-0" />
                        <span className="truncate">{project.default_branch}</span>
                    </span>
                    <span
                        className="flex min-w-0 items-center gap-1 rounded-full bg-tint px-2 py-0.5"
                        title={project.image}
                    >
                        <Icon name="build" className="size-3 shrink-0" />
                        <span className="truncate">{image}</span>
                        {digest && <Icon name="lock" className="size-3 shrink-0 text-muted" />}
                    </span>
                </p>
            </div>
            {mayChange && (
                <Link
                    href={`/projects/${project.id}/edit`}
                    className="flex min-h-10 shrink-0 items-center rounded-lg border border-rule px-3 text-sm hover:bg-paper"
                >
                    Change
                    <span className="sr-only"> {project.name}</span>
                </Link>
            )}
        </li>
    );
}

function Removed({ projects, mayRestore }: { projects: Project[]; mayRestore: boolean }) {
    return (
        <details className="mt-4 rounded-xl border border-rule bg-white text-sm shadow-sm">
            <summary className="cursor-pointer px-4 py-3 text-muted">Removed ({projects.length})</summary>
            <ul className="divide-y divide-rule border-t border-rule">
                {projects.map((project) => (
                    <li key={project.id} className="flex items-center gap-3 px-4 py-2">
                        <span className="min-w-0 flex-1 break-words">{project.name}</span>
                        {mayRestore && <BringBack project={project} />}
                    </li>
                ))}
            </ul>
        </details>
    );
}

function Card({ project, look = 'plain' }: { project: Project; look?: Look }) {
    const looks = {
        plain: 'border-rule',
        chosen: 'border-sign ring-2 ring-sign/25',
        near: 'border-sign',
        far: 'border-rule opacity-45',
    };
    return (
        <span
            className={`flex h-14 items-center gap-2.5 rounded-xl border bg-white px-3 text-left shadow-sm transition-opacity ${looks[look]}`}
        >
            <ProjectMark id={project.id} size="medium" />
            <span className="min-w-0">
                <span className="block truncate text-sm font-medium">{project.name}</span>
                <span className="block truncate text-xs text-muted" title={project.repo}>
                    {project.repo.split('/').slice(-2).join('/')}
                </span>
            </span>
        </span>
    );
}

function Links({
    projects,
    uses,
    chosen,
    mayLink,
}: {
    projects: Project[];
    uses: ProjectUse[];
    chosen: number | null;
    mayLink: boolean;
}) {
    const name = (id: number) => projects.find((project) => project.id === id)?.name;
    const shown = uses.filter((use) => chosen === null || use.project_id === chosen || use.used_project_id === chosen);
    return (
        <ul className="mt-4 divide-y divide-rule rounded-xl border border-rule bg-white text-sm shadow-sm">
            {shown.map((use) => (
                <li key={use.id} className="flex min-h-12 items-center gap-3 px-4 py-2">
                    <span className="min-w-0 flex-1 break-words">
                        <span className="font-medium">{name(use.project_id)}</span> uses{' '}
                        <span className="font-medium">{name(use.used_project_id)}</span>
                        {use.how && <span className="text-muted">: {use.how}</span>}
                    </span>
                    {mayLink && (
                        <button
                            type="button"
                            onClick={() => router.delete(`/project-uses/${use.id}`, { preserveScroll: true })}
                            aria-label={`Remove: ${name(use.project_id)} uses ${name(use.used_project_id)}`}
                            className="flex size-9 shrink-0 items-center justify-center rounded-lg text-muted hover:bg-paper hover:text-stop"
                        >
                            <Icon name="close" />
                        </button>
                    )}
                </li>
            ))}
        </ul>
    );
}

function AddLink({ projects, chosen }: { projects: Project[]; chosen: number | null }) {
    const field = 'h-11 w-full min-w-0 rounded-lg border border-rule bg-white px-3 text-sm';
    const options = projects.map((project) => (
        <option key={project.id} value={project.id}>
            {project.name}
        </option>
    ));
    return (
        <Form
            key={chosen ?? 'any'}
            action="/project-uses"
            method="post"
            resetOnSuccess
            options={{ preserveScroll: true }}
            className="mt-4 rounded-xl border border-rule bg-white p-4 shadow-sm"
        >
            {({ errors, processing }) => (
                <>
                    <h3 className="mb-3 text-sm font-medium">Link two projects</h3>
                    <div className="grid items-center gap-2 md:grid-cols-[1fr_auto_1fr_1.5fr_auto]">
                        <select
                            name="project_id"
                            aria-label="The project"
                            defaultValue={chosen ?? ''}
                            required
                            className={field}
                        >
                            <option value="" disabled>
                                This project
                            </option>
                            {options}
                        </select>
                        <span className="px-1 text-sm text-muted">uses</span>
                        <select
                            name="used_project_id"
                            aria-label="The project it uses"
                            defaultValue=""
                            required
                            className={field}
                        >
                            <option value="" disabled>
                                This one
                            </option>
                            {options}
                        </select>
                        <input
                            name="how"
                            aria-label="What for"
                            maxLength={200}
                            placeholder="For what? Such as: calls its API"
                            className={field}
                        />
                        <button
                            type="submit"
                            disabled={processing}
                            className="flex h-11 items-center justify-center gap-1.5 rounded-lg bg-sign px-4 text-sm font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                        >
                            <Icon name="chain" />
                            Link
                        </button>
                    </div>
                    {Object.values(errors).map((message) => (
                        <p key={String(message)} role="alert" className="mt-2 text-sm text-stop">
                            {String(message)}
                        </p>
                    ))}
                </>
            )}
        </Form>
    );
}
