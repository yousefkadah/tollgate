import { Form, Link, router } from '@inertiajs/react';
import { useState } from 'react';

import Layout from '../../components/Layout';
import { Icon } from '../../components/icons';
import { Logo } from '../../components/logos';
import { hostNames } from '../../components/map/LoopScene';
import { type ProjectUse, columnsOf } from '../../components/projects/columns';
import type { Project } from '../../types';

interface Owned {
    id: number;
    name: string;
    projects: Project[];
    uses: ProjectUse[];
    may_link: boolean;
    may_add: boolean;
}

export default function Index({ organizations }: { organizations: Owned[] }) {
    return (
        <Layout title="Projects">
            <h1 className="text-2xl font-semibold">Projects</h1>
            <p className="mt-1 mb-6 max-w-2xl text-sm text-muted">
                What your projects use from each other. A change to one then shows which others it may touch, and starts
                the run that follows there with one click.
            </p>
            {organizations.map((organization) => (
                <Organization key={organization.id} organization={organization} named={organizations.length > 1} />
            ))}
        </Layout>
    );
}

function Organization({ organization, named }: { organization: Owned; named: boolean }) {
    const { id, name, projects, uses, may_link: mayLink, may_add: mayAdd } = organization;
    const [chosen, setChosen] = useState<number | null>(null);
    const linked = new Set(uses.flatMap((use) => [use.project_id, use.used_project_id]));
    const together = projects.filter((project) => linked.has(project.id));
    const alone = projects.filter((project) => !linked.has(project.id));
    const choose = (project: number) => setChosen(project === chosen ? null : project);
    return (
        <section className="mb-10" aria-label={name}>
            <div className="mb-3 flex flex-wrap items-center justify-between gap-3">
                <h2 className="text-lg font-medium">{named ? name : 'How they fit together'}</h2>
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
            {together.length > 0 && <Picture projects={together} uses={uses} chosen={chosen} choose={choose} />}
            {alone.length > 0 && (
                <div className="mt-4">
                    {together.length > 0 && <h3 className="mb-2 text-sm text-muted">Not linked to another</h3>}
                    <ul className="flex flex-wrap gap-2">
                        {alone.map((project) => (
                            <li key={project.id} className="w-52">
                                <Card project={project} />
                            </li>
                        ))}
                    </ul>
                </div>
            )}
            {projects.length === 0 && (
                <p className="rounded-xl border border-dashed border-rule bg-white p-8 text-center text-muted">
                    No projects yet.
                </p>
            )}
            {projects.length === 1 && (
                <p className="mt-3 text-sm text-muted">Add a second project to say how the two fit together.</p>
            )}
            {uses.length > 0 && <Links projects={projects} uses={uses} chosen={chosen} mayLink={mayLink} />}
            {mayLink && projects.length > 1 && <AddLink projects={projects} chosen={chosen} />}
        </section>
    );
}

function Card({ project, look = 'plain' }: { project: Project; look?: 'plain' | 'chosen' | 'near' | 'far' }) {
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
            {project.code_host === 'local' ? (
                <Icon name="folder" className="size-5 shrink-0 text-muted" />
            ) : (
                <Logo service={project.code_host} name={hostNames[project.code_host]} bare size="size-5" />
            )}
            <span className="min-w-0">
                <span className="block truncate text-sm font-medium">{project.name}</span>
                <span className="block truncate text-xs text-muted" title={project.repo}>
                    {project.repo.split('/').slice(-2).join('/')}
                </span>
            </span>
        </span>
    );
}

const WIDE = 208;
const TALL = 56;
const ACROSS = 88;
const DOWN = 16;
const LANE = 14;

/** The linked projects in columns, what is used on the left and what uses it to its right. */
function Picture({
    projects,
    uses,
    chosen,
    choose,
}: {
    projects: Project[];
    uses: ProjectUse[];
    chosen: number | null;
    choose: (project: number) => void;
}) {
    const columns = columnsOf(projects, uses);
    const most = Math.max(...columns.map((column) => column.length));
    const height = most * (TALL + DOWN) - DOWN;
    const width = columns.length * (WIDE + ACROSS) - ACROSS;
    const at = new Map(
        columns.flatMap((column, x) => {
            const top = (height - (column.length * (TALL + DOWN) - DOWN)) / 2;
            return column.map(
                (project, y) => [project.id, { x: x * (WIDE + ACROSS), y: top + y * (TALL + DOWN) }] as const,
            );
        }),
    );
    // A link past a column runs below the cards, each in a lane of its own.
    const long = uses.filter((use) => {
        const [from, to] = [at.get(use.used_project_id), at.get(use.project_id)];
        return from && to && Math.abs(to.x - from.x) !== WIDE + ACROSS;
    });
    const whole = height + (long.length > 0 ? DOWN + long.length * LANE : 0);
    const touches = (use: ProjectUse) => use.project_id === chosen || use.used_project_id === chosen;
    const near = new Set(uses.filter(touches).flatMap((use) => [use.project_id, use.used_project_id]));
    const look = (id: number) =>
        chosen === null ? 'plain' : id === chosen ? 'chosen' : near.has(id) ? 'near' : ('far' as const);
    return (
        <div className="overflow-x-auto rounded-xl border border-rule bg-paper p-5">
            <div className="relative mx-auto" style={{ width, height: whole }}>
                <svg width={width} height={whole} className="absolute inset-0 overflow-visible" aria-hidden="true">
                    {uses.map((use) => {
                        const from = at.get(use.used_project_id);
                        const to = at.get(use.project_id);
                        if (!from || !to) return null;
                        const [x1, y1, x2, y2] = [from.x + WIDE, from.y + TALL / 2, to.x, to.y + TALL / 2];
                        const lane = height + DOWN + long.indexOf(use) * LANE;
                        // One that runs back, closing a circle, turns in the margin around the map.
                        const back = x2 < x1;
                        const bend = back ? 18 : ACROSS / 2;
                        const run = back ? 0 : ACROSS;
                        const way = long.includes(use)
                            ? `C${x1 + bend} ${y1} ${x1 + bend} ${lane} ${x1 + run} ${lane} L${x2 - run} ${lane} C${x2 - bend} ${lane} ${x2 - bend} ${y2} ${x2 - 7} ${y2}`
                            : `C${x1 + bend} ${y1} ${x2 - bend} ${y2} ${x2 - 7} ${y2}`;
                        const on = chosen !== null && touches(use);
                        return (
                            <g
                                key={use.id}
                                className={on ? 'text-sign' : 'text-muted'}
                                opacity={chosen && !on ? 0.2 : 1}
                            >
                                <path
                                    d={`M${x1} ${y1} ${way}`}
                                    fill="none"
                                    stroke="currentColor"
                                    strokeWidth={on ? 2.5 : 1.5}
                                />
                                <path
                                    d={`M${x2 - 8} ${y2 - 5} L${x2} ${y2} L${x2 - 8} ${y2 + 5} Z`}
                                    fill="currentColor"
                                />
                            </g>
                        );
                    })}
                </svg>
                <ul>
                    {projects.map((project) => {
                        const place = at.get(project.id)!;
                        return (
                            <li
                                key={project.id}
                                className="absolute"
                                style={{ left: place.x, top: place.y, width: WIDE }}
                            >
                                <button
                                    type="button"
                                    aria-pressed={project.id === chosen}
                                    onClick={() => choose(project.id)}
                                    className="block w-full"
                                >
                                    <Card project={project} look={look(project.id)} />
                                </button>
                            </li>
                        );
                    })}
                </ul>
            </div>
        </div>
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
