import { Link } from '@inertiajs/react';

import { Icon } from '../icons';
import { useChoice } from '../projects/choice';
import { Details, Problem } from './Details';
import { shortening, whyNot } from './shorter';
import { type Fix, type Stop, limitOf, lines, tooLong, ways } from './story';
import type { Files, Harness, Reads, Start, Way } from './types';

/** What stands at a stop: what is to be fixed there, the little worth knowing, and all of it on a press. */
export function Answer({
    stop,
    fixes,
    harness,
    files,
    way,
}: {
    stop: Stop;
    fixes: Fix[];
    harness: Harness;
    files: Files | undefined;
    way: Way;
}) {
    if (stop === 'read' && files === undefined && way.reads !== 'unknown') return <Reading />;
    return (
        <div className="mt-4">
            {stop === 'read' && files?.problem && <Unread project={harness.project.name} problem={files.problem} />}
            {fixes.map(({ file }) =>
                file ? (
                    <TooLong key={file.path} file={file} harness={harness} files={files!} way={way} />
                ) : (
                    <NoCheck key="checks" />
                ),
            )}
            <ul className="space-y-2.5 text-sm">
                {lines(stop, harness, files, way).map(({ icon, text, off }) => (
                    <li key={text} className={`flex gap-3 ${off ? 'text-muted' : ''}`}>
                        <Icon name={icon} className={`mt-0.5 size-4.5 shrink-0 ${off ? '' : 'text-sign'}`} />
                        <span className="min-w-0 break-words">{text}</span>
                    </li>
                ))}
            </ul>
            {!(stop === 'read' && files?.problem) && (
                <details className="mt-5 border-t border-rule pt-3">
                    <summary className="min-h-8 cursor-pointer text-sm font-medium hover:text-sign">
                        Show all of it
                    </summary>
                    <div className="mt-3">
                        <Details stop={stop} harness={harness} files={files} way={way} />
                    </div>
                </details>
            )}
        </div>
    );
}

const box = 'mb-4 rounded-xl bg-amber/15 p-4 text-sm ring-1 ring-amber/60';

/** A file that is too long, and the run that shortens it, or why none can. */
function TooLong({ file, harness, files, way }: { file: Start; harness: Harness; files: Files; way: Way }) {
    const { to } = useChoice();
    const { shorter } = file;
    const limit = limitOf(files, way);
    const claude = ways[way.key].agent === 'claude-code';
    return (
        <div className={box}>
            <p className="flex gap-3">
                <Icon name="warning" className="mt-0.5 size-4.5 shrink-0" />
                <span className="min-w-0 break-words">{tooLong(file, way.reads as Reads, limit!)}</span>
            </p>
            <div className="mt-3 flex flex-wrap items-center gap-x-4 gap-y-2 sm:pl-7.5">
                {shorter === null ? (
                    <p>
                        Keep in it what every task needs, and move the rest into files that are read only when a task
                        needs them.
                    </p>
                ) : shorter.hindered ? (
                    <p className="min-w-0 break-words">
                        {whyNot(file.path, shorter.hindered)}{' '}
                        {shorter.hindered.why === 'closed' && (
                            <Link href={to('/rule-sets')} className="font-medium text-sign hover:underline">
                                See the rules
                            </Link>
                        )}
                    </p>
                ) : harness.may_start ? (
                    <>
                        <Link
                            href={shortening(harness.project.id, file.path, way)}
                            className="flex min-h-10 items-center gap-2 rounded-lg bg-sign px-4 font-medium text-white hover:bg-sign-deep"
                        >
                            <Icon name="edit" className="size-4" />
                            {claude ? 'Let Claude shorten it' : 'Let an agent shorten it'}
                        </Link>
                        <span className="text-muted">You read the shorter one before it counts.</span>
                    </>
                ) : (
                    <p>Whoever may start runs here can let an agent shorten it.</p>
                )}
            </div>
        </div>
    );
}

function NoCheck() {
    const { to } = useChoice();
    return (
        <p className={`${box} flex gap-3`}>
            <Icon name="warning" className="mt-0.5 size-4.5 shrink-0" />
            <span>
                Nothing tries its change out before you read it.{' '}
                <Link href={to('/rule-sets')} className="font-medium text-sign hover:underline">
                    Add a check to the rules
                </Link>
            </span>
        </p>
    );
}

function Unread({ project, problem }: { project: string; problem: string }) {
    const { to } = useChoice();
    return (
        <div className="mb-4 rounded-xl bg-stop/10 p-4 text-sm ring-1 ring-stop/30">
            <p className="flex gap-3">
                <Icon name="warning" className="mt-0.5 size-4.5 shrink-0 text-stop" />
                <span className="min-w-0 break-words">
                    Tollgate couldn’t open the code of {project}, and no run can start there until it can. Look at{' '}
                    <Link href={to('/projects')} className="font-medium text-sign hover:underline">
                        where its code is
                    </Link>
                    .
                </span>
            </p>
            <details className="mt-2 sm:pl-7.5">
                <summary className="min-h-8 cursor-pointer hover:text-sign">What it was told</summary>
                <Problem text={problem} />
            </details>
        </div>
    );
}

function Reading() {
    return (
        <p className="mt-4 flex items-center gap-2.5 text-sm text-muted">
            <span className="size-4 animate-spin rounded-full border-2 border-sign/30 border-t-sign motion-reduce:animate-none" />
            Reading the project’s files&hellip;
        </p>
    );
}
