import CommandBox from '../CommandBox';
import { Text } from '../changes/Text';
import { Icon } from '../icons';
import { removal } from './removal';

const NAMED = 8;

/** Links to other repositories, which no copy of a project holds and no agent may change. */
export function LeftOut({ paths, stray }: { paths: string[]; stray: boolean }) {
    const command = stray ? removal(paths) : null;
    const one = paths.length === 1;
    return (
        <section className="rounded-xl border border-rule p-4 text-sm">
            <h4 className="font-medium">
                {one ? '1 link to another repository' : `${paths.length} links to other repositories`}
            </h4>
            <div className="mt-3 grid items-stretch gap-2 sm:grid-cols-[1fr_1.5fr]">
                <div className="flex items-center gap-2 rounded-lg bg-tint px-3 py-2">
                    <Icon name="folder" className="size-5 shrink-0 text-sign" />
                    <span>
                        <span className="block font-medium">In every copy</span>
                        <span className="text-muted">All the other files</span>
                    </span>
                </div>
                <div className="min-w-0 rounded-lg border border-dashed border-muted/60 px-3 py-2">
                    <span className="flex items-center gap-2 font-medium">
                        <Icon name="chain" className="size-4 shrink-0 text-muted" />
                        Left out, and closed to agents
                    </span>
                    <LinkPaths paths={paths} />
                </div>
            </div>
            <p className="mt-3 text-muted">
                {stray
                    ? `Nothing in the project says where ${one ? 'it leads' : 'they lead'}, so ${one ? 'it was' : 'they were'} probably committed by accident. That doesn’t get in the way: ${one ? 'it stays as it is' : 'they stay as they are'} in every change.`
                    : `${one ? 'Its' : 'Their'} files aren’t in the copy, so a check that needs them fails. ${one ? 'It stays as it is' : 'They stay as they are'} in every change.`}
            </p>
            {command && (
                <details className="mt-2">
                    <summary className="cursor-pointer text-sign">Take {one ? 'it' : 'them'} off the branch</summary>
                    <p className="my-2 text-muted">
                        Run this in the project’s folder, then commit. What is in {one ? 'the folder' : 'those folders'}{' '}
                        on your computer stays.
                    </p>
                    <CommandBox command={command} />
                </details>
            )}
        </section>
    );
}

/** The paths of such links, the first few by name. */
export function LinkPaths({ paths }: { paths: string[] }) {
    return (
        <ul className="mt-1.5 flex flex-wrap gap-1">
            {paths.slice(0, NAMED).map((path) => (
                <li key={path} className="rounded bg-paper px-1.5 py-0.5 font-mono text-xs break-all">
                    <Text text={path} />
                </li>
            ))}
            {paths.length > NAMED && (
                <li className="px-1.5 py-0.5 text-xs text-muted">and {paths.length - NAMED} more</li>
            )}
        </ul>
    );
}
