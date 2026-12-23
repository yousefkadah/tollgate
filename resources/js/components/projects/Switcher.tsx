import { Link, router, usePage } from '@inertiajs/react';
import { type KeyboardEvent, useEffect, useRef, useState } from 'react';

import type { ListedProject } from '../../types';
import { Icon } from '../icons';
import { Dot } from '../overview';
import { AllMark, ProjectMark } from './Mark';
import { about, follows, isShared, landing, offered, pin, pinned, useChoice, waits } from './choice';

/** From how many projects on the list can be searched. */
const SEARCHED = 6;

/** Picks the project the pages are about. There is nothing to pick with fewer than two. */
export function Switcher({ look }: { look: 'whole' | 'icons' | 'fits' | 'bar' }) {
    const { url } = usePage();
    const { id, project, projects } = useChoice();
    const [open, setOpen] = useState(false);
    const place = useRef<HTMLDivElement>(null);
    const button = useRef<HTMLButtonElement>(null);
    useEffect(() => {
        if (!open) return;
        const away = (event: PointerEvent) => {
            if (!place.current?.contains(event.target as Node)) setOpen(false);
        };
        document.addEventListener('pointerdown', away);
        return () => document.removeEventListener('pointerdown', away);
    }, [open]);
    if (projects.length < 2) return null;

    const elsewhere = projects.filter((one) => one.id !== id).reduce((sum, one) => sum + one.waiting, 0);
    const name = project?.name ?? 'All projects';
    const words = { whole: '', bar: '', icons: 'sr-only', fits: 'sr-only xl:not-sr-only' }[look];
    const frame = {
        whole: 'w-full gap-2.5 px-2.5',
        bar: 'max-w-44 gap-2 px-2',
        icons: 'mx-auto size-11 justify-center',
        fits: 'mx-auto w-11 justify-center xl:w-full xl:justify-start xl:gap-2.5 xl:px-2.5',
    }[look];
    const extras = look === 'icons' ? 'hidden' : look === 'fits' ? 'hidden xl:block' : '';
    const close = () => {
        setOpen(false);
        button.current?.focus();
    };
    return (
        <div
            ref={place}
            className={look === 'bar' ? '' : 'relative'}
            onKeyDown={(event) => {
                if (event.key !== 'Escape' || !open) return;
                event.stopPropagation();
                event.preventDefault();
                close();
            }}
        >
            <button
                ref={button}
                type="button"
                onClick={() => setOpen(!open)}
                aria-haspopup="dialog"
                aria-expanded={open}
                title={`Showing ${name}. Choose a project`}
                className={`relative flex h-11 items-center rounded-lg border text-left text-sm ${
                    project ? 'border-sign bg-tint/50' : 'border-rule bg-white'
                } hover:border-sign ${frame}`}
            >
                {project ? <ProjectMark id={project.id} size="medium" /> : <AllMark />}
                <span className={`min-w-0 flex-1 ${words}`}>
                    <span className="sr-only">Project: </span>
                    <span className="block truncate font-medium">{name}</span>
                </span>
                <Icon name="switch" className={`size-4 shrink-0 text-muted ${extras}`} />
                {project && elsewhere > 0 && (
                    <span className="absolute -top-1 -right-1">
                        <Dot color="bg-amber" size="size-3" />
                        <span className="sr-only">Something waits for you in another project.</span>
                    </span>
                )}
            </button>
            {open && (
                <Choices
                    look={look}
                    chosen={id}
                    projects={projects}
                    choose={(wanted) => {
                        close();
                        // A page about one thing leads to its list, even for the project already chosen.
                        if (wanted === id && (follows(url) || isShared(url))) return;
                        router.visit(about(landing(url), wanted ?? 'all'));
                    }}
                />
            )}
        </div>
    );
}

function Choices({
    look,
    chosen,
    projects,
    choose,
}: {
    look: string;
    chosen: number | null;
    projects: ListedProject[];
    choose: (id: number | null) => void;
}) {
    const [text, setText] = useState('');
    const [pins, setPins] = useState(pinned);
    const panel = useRef<HTMLDivElement>(null);
    const searched = projects.length >= SEARCHED;
    const shown = offered(projects, text, pins);
    const several = new Set(projects.map((project) => project.organization_id)).size > 1;
    useEffect(() => {
        // On a touch screen the keyboard would cover the list.
        const types = searched && !window.matchMedia('(pointer: coarse)').matches;
        panel.current?.querySelector<HTMLElement>(types ? 'input' : '[aria-current="true"]')?.focus();
    }, [searched]);

    // The arrows go through the projects, from the search on.
    const move = (event: KeyboardEvent) => {
        const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
        if (!step) return;
        event.preventDefault();
        const stops = [...(panel.current?.querySelectorAll<HTMLElement>('input, [data-choice]') ?? [])];
        const at = stops.indexOf(document.activeElement as HTMLElement);
        stops[(at + step + stops.length) % stops.length]?.focus();
    };
    const place = look === 'bar' ? 'inset-x-2 top-full mt-1' : 'top-full left-0 mt-1 w-80 max-w-[calc(100vw-2rem)]';
    return (
        <div
            ref={panel}
            role="dialog"
            aria-label="Choose a project"
            onKeyDown={move}
            className={`absolute z-40 rounded-xl border border-rule bg-white p-1.5 shadow-xl ${place}`}
        >
            {searched && (
                <form
                    onSubmit={(event) => {
                        event.preventDefault();
                        if (shown[0]) choose(shown[0].id);
                    }}
                    className="p-1"
                >
                    <input
                        type="search"
                        value={text}
                        onChange={(event) => setText(event.target.value)}
                        aria-label="Find a project"
                        placeholder="Find a project"
                        autoComplete="off"
                        className="h-10 w-full rounded-lg border border-rule bg-paper/50 px-3 text-sm"
                    />
                </form>
            )}
            <ul className="max-h-[60vh] overflow-y-auto">
                {text === '' && (
                    <li>
                        <button
                            type="button"
                            data-choice
                            aria-current={chosen === null}
                            onClick={() => choose(null)}
                            className={`flex min-h-11 w-full items-center gap-2.5 rounded-lg px-2.5 text-left text-sm ${
                                chosen === null ? 'bg-tint font-medium text-sign' : 'hover:bg-paper'
                            }`}
                        >
                            <AllMark />
                            <span className="flex-1">All projects</span>
                            <Standing projects={projects} />
                        </button>
                    </li>
                )}
                {shown.map((project) => {
                    const isPinned = pins.includes(project.id);
                    return (
                        <li key={project.id} className="group relative">
                            <button
                                type="button"
                                data-choice
                                aria-current={chosen === project.id}
                                onClick={() => choose(project.id)}
                                className={`flex min-h-11 w-full items-center gap-2.5 rounded-lg py-1.5 pl-2.5 text-left text-sm ${
                                    searched ? 'pr-11' : 'pr-2.5'
                                } ${chosen === project.id ? 'bg-tint font-medium text-sign' : 'hover:bg-paper'}`}
                            >
                                <ProjectMark id={project.id} size="medium" />
                                <span className="min-w-0 flex-1">
                                    <span className="block truncate">{project.name}</span>
                                    {(project.team || several) && (
                                        <span className="block truncate text-xs font-normal text-muted">
                                            {[several && project.organization, project.team]
                                                .filter(Boolean)
                                                .join(' · ')}
                                        </span>
                                    )}
                                </span>
                                <Standing projects={[project]} />
                            </button>
                            {searched && (
                                <button
                                    type="button"
                                    onClick={() => setPins(pin(project.id))}
                                    aria-pressed={isPinned}
                                    title={isPinned ? 'Unpin' : 'Keep at the top'}
                                    className={`absolute inset-y-0 right-1 my-auto flex size-9 items-center justify-center rounded-lg hover:text-sign focus-visible:opacity-100 ${
                                        isPinned
                                            ? 'text-sign'
                                            : 'text-muted sm:opacity-0 sm:group-focus-within:opacity-100 sm:group-hover:opacity-100'
                                    }`}
                                >
                                    <Icon name="pin" className="size-4" />
                                    <span className="sr-only">
                                        {isPinned ? 'Unpin' : 'Pin'} {project.name}
                                    </span>
                                </button>
                            )}
                        </li>
                    );
                })}
                {shown.length === 0 && (
                    <li className="px-3 py-4 text-center text-sm text-muted">No project is called that.</li>
                )}
            </ul>
            <Link
                href="/projects"
                className="mt-1 flex min-h-10 items-center gap-2.5 rounded-b-lg border-t border-rule px-2.5 text-sm text-muted hover:text-sign"
            >
                <Icon name="folder" className="mx-1.5 size-4" />
                See how they fit together
            </Link>
        </div>
    );
}

/** What waits for a person and what runs in `projects`, each only where there is some. */
function Standing({ projects }: { projects: ListedProject[] }) {
    const waiting = projects.reduce((sum, project) => sum + project.waiting, 0);
    const running = projects.reduce((sum, project) => sum + project.running, 0);
    return (
        <span className="flex shrink-0 items-center gap-1.5 text-xs font-medium tabular-nums">
            {running > 0 && (
                <span
                    title={`${running} under way`}
                    className="flex items-center gap-1 rounded-full bg-live/15 px-2 py-0.5 text-live-deep"
                >
                    <Dot color="bg-live" pulse size="size-1.5" />
                    {running}
                    <span className="sr-only"> under way</span>
                </span>
            )}
            {waiting > 0 && (
                <span title={`${waits(projects)} for you`} className="rounded-full bg-amber px-2 py-0.5 text-ink">
                    {waits(projects)}
                    <span className="sr-only"> for you</span>
                </span>
            )}
        </span>
    );
}

/** What a page needs said about the choice: that it holds for all, or that the project asked for isn't there. */
export function ChoiceNote({ shared }: { shared: boolean }) {
    const { missing, project, projects } = useChoice();
    const { url } = usePage();
    if (missing) {
        return (
            <p role="status" className="mb-5 flex items-center gap-2 rounded-lg bg-amber/25 px-4 py-2.5 text-sm">
                <Icon name="folder" className="size-4 shrink-0" />
                That project isn’t here, or you can’t see it. This shows all your projects.
            </p>
        );
    }
    if (!shared || !project || projects.length < 2) return null;
    return (
        <p
            key={url}
            className="mb-5 flex flex-wrap items-center gap-x-2 gap-y-1 rounded-lg border border-rule bg-white px-4 py-2.5 text-sm text-muted"
        >
            <AllMark size="small" />
            This page is the same for all projects.
            <Link href={about('/dashboard', project.id)} className="text-sign underline-offset-2 hover:underline">
                Back to {project.name}
            </Link>
        </p>
    );
}

/** The other projects where something waits, so narrowing a page hides nothing that needs a person. */
export function Elsewhere() {
    const { id, projects } = useChoice();
    if (id === null) return null;
    const there = projects.filter((project) => project.id !== id && project.waiting > 0);
    if (there.length === 0) return null;
    return (
        <div className="mb-5 flex flex-wrap items-center gap-2 rounded-lg bg-amber/20 px-4 py-2.5 text-sm">
            <Icon name="waiting" className="size-4 shrink-0" />
            <span>More waits for you in</span>
            {there
                .sort((a, b) => b.waiting - a.waiting)
                .map((project) => (
                    <Link
                        key={project.id}
                        href={about('/dashboard', project.id)}
                        className="flex min-h-9 min-w-0 items-center gap-1.5 rounded-full border border-rule bg-white pr-3 pl-1.5 hover:border-sign"
                    >
                        <ProjectMark id={project.id} />
                        <span className="truncate font-medium">{project.name}</span>
                        <span className="tabular-nums">{waits([project])}</span>
                    </Link>
                ))}
        </div>
    );
}
