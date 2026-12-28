import { Said } from '../Said';
import { Icon } from '../icons';
import { lasting } from '../map/LoopScene';
import { type Step, type Working, iconOf, lookedFor, placeOf, soFar, told } from './words';

/** How many changed files are named. The others are counted. */
const NAMED = 6;

/** Every Claude Code at work: what it does now, what it did before that, and what it says. */
export function AtWork({ agents }: { agents: Working[] }) {
    const several = agents.length > 1;
    return (
        <ul className={`grid gap-px border-t border-rule bg-rule ${several ? '@3xl:grid-cols-2' : ''}`}>
            {agents.map((agent) => (
                <li
                    key={agent.run}
                    className={`min-w-0 bg-white p-4 sm:p-5 ${several ? '@3xl:last:odd:col-span-2' : ''}`}
                >
                    {several && (
                        <p className="mb-3 flex items-baseline justify-between gap-3">
                            <span className="min-w-0 font-semibold break-words">{agent.title ?? 'The lead'}</span>
                            <span className="shrink-0 text-sm text-muted tabular-nums">{lasting(agent.since)}</span>
                        </p>
                    )}
                    <div className={several ? 'space-y-4' : 'grid gap-x-8 gap-y-4 @3xl:grid-cols-2'}>
                        <Steps steps={agent.steps} plans={agent.plans} />
                        <Result agent={agent} />
                    </div>
                </li>
            ))}
        </ul>
    );
}

/** The step it is at, with the ones before it on the same line back to the start. */
function Steps({ steps, plans }: { steps: Step[]; plans: boolean }) {
    const [now, ...before] = [...steps].reverse();
    return (
        <div className="min-w-0">
            <p
                key={now ? `${steps.length} ${now.does} ${now.what}` : 'none'}
                className="step-in flex items-center gap-3"
                aria-live="off"
            >
                <span className="relative flex size-10 shrink-0 items-center justify-center rounded-full bg-tint text-sign">
                    <Icon name={now ? iconOf(now) : 'progress'} className="size-5" />
                    <span className="absolute inset-0 rounded-full border-2 border-live opacity-40 motion-safe:animate-ping" />
                </span>
                <span className="min-w-0">
                    <span className="block text-sm text-muted">
                        {now ? told(now, true) : plans ? 'Reads the task, to plan' : 'Reads the task'}
                    </span>
                    {now && <What step={now} now />}
                </span>
            </p>
            {before.length > 0 && (
                <ol className="mt-1 ml-5 space-y-1.5 border-l-2 border-rule py-2 pl-8 text-sm" aria-label="Before that">
                    {before.slice(0, 4).map((step, index) => (
                        <li
                            key={index}
                            className="flex min-w-0 items-baseline gap-1.5 text-muted"
                            style={{ opacity: 1 - index * 0.18 }}
                        >
                            <span className="shrink-0">{told(step, false)}</span>
                            <What step={step} />
                        </li>
                    ))}
                </ol>
            )}
        </div>
    );
}

/** The file a step is about, or what it looked for. */
function What({ step, now = false }: { step: Step; now?: boolean }) {
    if (step.does === 'searches') {
        const pattern = lookedFor(step.what);
        return pattern === null ? null : (
            <span className={`block truncate font-mono ${now ? 'font-semibold' : 'text-xs'}`} title={step.what}>
                {pattern}
            </span>
        );
    }
    const { folder, name } = placeOf(step.what);
    return (
        <span className={`block min-w-0 truncate font-mono ${now ? '' : 'text-xs'}`} title={step.what}>
            <span className={now ? 'text-muted' : ''}>{folder}</span>
            <span className={now ? 'font-semibold' : ''}>{name}</span>
        </span>
    );
}

/** What came of it so far, and its last words. */
function Result({ agent }: { agent: Working }) {
    const { changed, says } = agent;
    const count = soFar(agent);
    if (!count && !says) return null;
    return (
        <div className="min-w-0 space-y-3 text-sm">
            {says && (
                <div className="max-h-28 overflow-y-auto rounded-lg rounded-tl-none bg-paper px-3 py-2">
                    <Said text={says} />
                </div>
            )}
            {count && <p className="text-muted">{count}</p>}
            <Changed files={changed} />
        </div>
    );
}

/** The files it changed so far, by name. */
export function Changed({ files }: { files: string[] }) {
    if (files.length === 0) return null;
    return (
        <ul className="flex flex-wrap gap-1.5" aria-label="Changed files">
            {files.slice(0, NAMED).map((path) => (
                <li
                    key={path}
                    title={path}
                    className="flex max-w-full items-center gap-1.5 rounded-md border border-rule px-2 py-0.5 font-mono text-xs"
                >
                    <Icon name="edit" className="size-3 text-sign" />
                    <span className="truncate">{path}</span>
                </li>
            ))}
            {files.length > NAMED && (
                <li className="px-1 py-0.5 text-xs text-muted">and {files.length - NAMED} more</li>
            )}
        </ul>
    );
}
