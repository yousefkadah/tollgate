import { Icon } from '../icons';
import { ProjectLink, ProjectName } from '../projects/Mark';
import { type Reach, counted, lanes } from './reach';
import { dataClassLabels } from './summary';

/** How many projects a lane names before it counts them. */
const NAMED = 6;

const label = (name: string) => dataClassLabels[name]?.label ?? name;

/** The projects a version would stop, drawn as the four kinds of code with a gate at its limit. */
export function WouldStop({ reach, inShadow }: { reach: Reach; inShadow: boolean }) {
    const stopped = reach.projects.filter((project) => project.stopped);
    const one = stopped.length === 1;
    return (
        <section
            aria-labelledby="would-stop"
            className="mb-8 rounded-xl border border-stop/40 bg-white p-5 shadow-sm ring-4 ring-stop/5"
        >
            <h2 id="would-stop" className="flex items-start gap-3 text-lg font-semibold">
                <span className="flex size-8 shrink-0 items-center justify-center rounded-full bg-stop text-white">
                    <Icon name="blocked" />
                </span>
                <span className="min-w-0 pt-0.5 break-words">
                    {inShadow ? 'Once in force, this stops' : 'This stops'} every run on {counted(stopped)}
                </span>
            </h2>
            <p className="mt-2 max-w-2xl text-sm text-muted">
                This version lets agents work on {reach.limit} code at most.{' '}
                {one ? 'This project’s code is' : 'The code of these projects is'} more sensitive than that, so no run
                would start there any more.
            </p>
            <ol className="mt-4 grid gap-1.5 md:grid-cols-4 md:gap-0">
                {lanes(reach).map(({ name, open, projects }) => (
                    <li
                        key={name}
                        className={`flex min-w-0 flex-col gap-2 border-l-4 px-3 py-2.5 md:border-t-4 md:border-l-0 ${
                            open ? 'border-sign bg-tint/50' : 'border-stop/70 bg-stop/5'
                        }`}
                    >
                        <p className="flex items-center gap-1.5 text-sm font-medium">
                            <Icon
                                name={open ? 'check' : 'blocked'}
                                className={`size-4 ${open ? 'text-sign' : 'text-stop'}`}
                            />
                            {label(name)}
                            <span className="font-normal text-muted">{open ? 'runs go on' : 'no runs'}</span>
                        </p>
                        {projects.length > 0 && (
                            <p className="flex min-w-0 flex-wrap items-center gap-1.5 text-sm">
                                {projects.slice(0, NAMED).map((project) => (
                                    <ProjectLink key={project.id} id={project.id} name={project.name} />
                                ))}
                                {projects.length > NAMED && (
                                    <span className="text-muted">and {projects.length - NAMED} more</span>
                                )}
                            </p>
                        )}
                    </li>
                ))}
            </ol>
            <p className="mt-4 max-w-2xl text-sm text-muted">
                To let them run, propose a version with a higher “Most sensitive code”. If{' '}
                {one ? 'its code' : 'the code of one'} really is {reach.limit}, whoever runs Tollgate can say so with{' '}
                <code className="font-mono text-xs text-ink">tollgate:change-project</code>.
            </p>
        </section>
    );
}

/** The same in a line, for a pack that nobody added yet. */
export function PackStops({
    projects,
    limit,
    where,
}: {
    projects: { id: number; name: string }[];
    limit: string;
    /** The organization, where there are several. */
    where: string | null;
}) {
    return (
        <div className="mt-3 flex items-start gap-2.5 rounded-lg border border-stop/30 bg-stop/5 px-3 py-2.5 text-sm">
            <Icon name="blocked" className="mt-0.5 size-4 shrink-0 text-stop" />
            <div className="min-w-0">
                <p>
                    <span className="font-medium">
                        It would stop every run on {counted(projects)}
                        {where && ` in ${where}`}.
                    </span>{' '}
                    <span className="text-muted">It lets agents work on {limit} code at most.</span>
                </p>
                <p className="mt-1.5 flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1">
                    {projects.slice(0, NAMED).map((project) => (
                        <ProjectName key={project.id} id={project.id} name={project.name} />
                    ))}
                    {projects.length > NAMED && <span className="text-muted">and {projects.length - NAMED} more</span>}
                </p>
            </div>
        </div>
    );
}
