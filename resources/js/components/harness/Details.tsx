import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { Icon, type IconName } from '../icons';
import { useChoice } from '../projects/choice';
import { type Stop, count, given, inSandbox, limitOf, lineSays, skills, usesSetup } from './story';
import type { Files, Harness, Reader, Reads, Start, Way } from './types';

interface Shown {
    harness: Harness;
    files: Files | undefined;
    way: Way;
}

/** All there is to know about the answer at a stop. */
export function Details({ stop, ...shown }: Shown & { stop: Stop }) {
    const parts: Record<Stop, (shown: Shown) => ReactNode> = {
        read: Told,
        do: CanUse,
        closed: KeptIn,
        checks: Checked,
    };
    const Part = parts[stop];
    return <Part {...shown} />;
}

function Told({ harness, files, way }: Shown) {
    const { lessons } = harness;
    if (files === undefined || files.problem) return null;
    const read = given(files, way);
    const limit = limitOf(files, way);
    return (
        <>
            {read.length > 0 && <Lengths files={read} limit={limit} reads={way.reads as Reads} />}
            {way.reads === 'handed' && read.length > 0 && (
                <p className="mb-5 max-w-3xl text-sm">
                    Nobody sits beside it, so it starts without the settings and hooks that are in the folder, and
                    nothing in there starts by itself.
                    {read.some((file) => !file.over) &&
                        ' Tollgate gives it the instructions with your task, as they were when the run began.'}
                </p>
            )}
            <ul className="space-y-2.5 text-sm">
                <Fact icon="lessons" off={lessons.on === false}>
                    {lessons.on === false ? (
                        'No lessons from earlier runs: the rules turn them off'
                    ) : (
                        <>
                            <To href="/lessons">{count(lessons.kept, 'lesson')}</To> from earlier runs
                        </>
                    )}
                </Fact>
                <Fact icon="guard">
                    The <To href="/security">security lists</To> that its task touches
                </Fact>
            </ul>
            <WhoMayChange files={files} />
        </>
    );
}

/** Each file by its length, with a line where it gets too long. */
function Lengths({ files, limit, reads }: { files: Start[]; limit: number | null; reads: Reads }) {
    const longest = Math.max(...files.map((file) => file.characters), (limit ?? 0) * 1.1, 1);
    const share = (characters: number) => `${(characters / longest) * 100}%`;
    return (
        <ul className="mb-5 space-y-3" aria-label="What it reads, by length">
            {files.map((file) => (
                <li key={file.path} className="text-sm">
                    <p className="mb-1 flex flex-wrap items-baseline justify-between gap-x-4">
                        <span className="min-w-0">
                            <code className="font-medium break-all">{file.path}</code>
                            {file.through && (
                                <span className="text-muted">
                                    , because <code className="break-all">{file.through}</code> names it
                                </span>
                            )}
                        </span>
                        <span className="text-muted tabular-nums">{count(file.characters, 'character')}</span>
                    </p>
                    <span aria-hidden="true" className="relative block h-3 rounded bg-paper">
                        <span
                            className={`block h-full min-w-1 rounded ${file.over ? 'bg-amber' : 'bg-sign'}`}
                            style={{ width: share(file.characters) }}
                        />
                        {limit !== null && (
                            <span className="absolute -inset-y-1 w-0.5 bg-stop" style={{ left: share(limit) }} />
                        )}
                    </span>
                </li>
            ))}
            {limit !== null && (
                <li className="flex items-center gap-2 text-xs text-muted">
                    <span aria-hidden="true" className="h-3.5 w-0.5 bg-stop" />
                    {lineSays(reads, limit)}
                </li>
            )}
        </ul>
    );
}

const readers: Record<Reader, string> = { claude: 'Claude Code', codex: 'Codex', gemini: 'Gemini' };

/** Every instruction file of the project, who reads it at its start, and whether agents may change it. */
function WhoMayChange({ files }: { files: Files }) {
    const listed = files.list.filter((file) => file.kind === 'instructions');
    if (listed.length === 0) return null;
    const readBy = (path: string) =>
        (Object.keys(readers) as Reader[])
            .filter((reader) => files.given[reader]?.some((file) => file.path === path))
            .map((reader) => readers[reader]);
    return (
        <details className="mt-5 border-t border-rule pt-4 text-sm">
            <summary className="min-h-8 cursor-pointer font-medium hover:text-sign">
                {count(listed.length, 'file')} in the project {listed.length === 1 ? 'instructs' : 'instruct'} agents
            </summary>
            <ul className="mt-2 divide-y divide-rule">
                {listed.map(({ path, may_change }) => {
                    const by = readBy(path);
                    return (
                        <li key={path} className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 py-2">
                            <span className="min-w-0">
                                <code className="font-medium break-all">{path}</code>
                                <span className="block text-xs text-muted">
                                    {by.length > 0
                                        ? `Read at the start by ${by.join(' and ')}`
                                        : 'Not read at the start'}
                                </span>
                            </span>
                            {may_change !== null && (
                                <span className="flex items-center gap-1.5 text-xs text-muted">
                                    <Icon name={may_change ? 'edit' : 'lock'} className="size-3.5" />
                                    {may_change ? 'Agents may change it' : 'Closed to agents'}
                                </span>
                            )}
                        </li>
                    );
                })}
            </ul>
            {files.more > 0 && (
                <p className="mt-2 text-xs text-muted">
                    The project has {files.more.toLocaleString('en-US')} more files for agents than are looked at here.
                </p>
            )}
            <p className="mt-2 text-xs text-muted">
                When an agent changes one of these, the run’s page says so beside Approve. To close them to agents,
                protect them in the <To href="/rule-sets">rules</To>.
            </p>
        </details>
    );
}

function CanUse({ harness, files, way }: Shown) {
    const page = way.key === 'page';
    const names = files && usesSetup(way) ? skills(files) : [];
    const setup = files?.list.filter((file) => file.kind === 'setup') ?? [];
    return (
        <>
            <ul className="space-y-2.5 text-sm">
                <Fact icon="folder">Its own copy of the project’s files</Fact>
                <Fact icon="terminal" off={page}>
                    {page
                        ? 'No commands: Tollgate runs the checks when it is done'
                        : inSandbox(way)
                          ? 'Any command, inside a sandbox that is thrown away afterwards'
                          : 'Commands inside Claude Code’s own sandbox, and it asks you for the rest'}
                </Fact>
                <Fact icon="integrations" off={page || inSandbox(way)}>
                    {way.key === 'terminal' ? 'The internet, where you let it' : 'No internet'}
                </Fact>
                {inSandbox(way) && (
                    <Fact icon="layers" off={harness.services === 0}>
                        {harness.services > 0
                            ? `${count(harness.services, 'service')}, such as a database, only for this run`
                            : 'No services, such as a database'}
                    </Fact>
                )}
                {files && !files.problem && (
                    <>
                        <Fact icon="assist" off={names.length === 0}>
                            {names.length > 0 ? (
                                <>
                                    {count(names.length, 'skill or command', 'skills and commands')} of the project
                                    <Chips of={names} />
                                </>
                            ) : page ? (
                                'None of the project’s skills'
                            ) : (
                                'The project has no skills'
                            )}
                        </Fact>
                        {setup.length > 0 && (
                            <Fact icon="switch" off={!usesSetup(way)}>
                                {usesSetup(way)
                                    ? 'The project’s own settings and tool servers for agents'
                                    : 'None of the project’s own settings and tool servers'}
                                <Chips of={setup.map((file) => file.path)} />
                            </Fact>
                        )}
                    </>
                )}
            </ul>
            <More href="/rule-sets">What agents may use is in the rules</More>
        </>
    );
}

function KeptIn({ harness, way }: Shown) {
    const { writable, protected: closed, sensitive, max_changed_files, budget_cents } = harness.kept_in;
    const narrow = writable.filter((level) => !level.includes('**'));
    return (
        <>
            <ul className="space-y-2.5 text-sm">
                <Fact icon="edit">
                    {narrow.length === 0 ? (
                        'It may change any file that isn’t closed'
                    ) : (
                        <>
                            It may only change
                            {narrow.map((level) => (
                                <Chips key={level.join()} of={level} />
                            ))}
                        </>
                    )}
                </Fact>
                <Fact icon="lock" off={closed.length === 0}>
                    {closed.length === 0 ? (
                        'The rules close no file to it'
                    ) : (
                        <>
                            Closed to it
                            <Chips of={closed} />
                        </>
                    )}
                </Fact>
                {sensitive.length > 0 && (
                    <Fact icon="eye">
                        Sensitive: it may change these, and its change counts as riskier then
                        <Chips of={sensitive} />
                    </Fact>
                )}
                {max_changed_files !== null && (
                    <Fact icon="copy">At most {count(max_changed_files, 'changed file')}</Fact>
                )}
                <Fact icon="cost">
                    {inSandbox(way)
                        ? budget_cents === null
                            ? 'What one run may spend is set with its model'
                            : `At most $${(budget_cents / 100).toLocaleString('en-US')} for one run`
                        : 'It uses your own Claude plan, up to that plan’s limits'}
                </Fact>
            </ul>
            <More href="/rule-sets">Change what keeps it in</More>
        </>
    );
}

function Checked({ harness }: Shown) {
    const { checks, reviewers, security } = harness.checked;
    const { first, sent_back, delivered } = harness.learned;
    return (
        <>
            <ul className="space-y-2.5 text-sm">
                <Fact icon="check" off={checks.length === 0}>
                    {checks.length === 0 ? (
                        'No checks: the rules ask for none'
                    ) : (
                        <>
                            Checks it can’t reach or change
                            <Chips of={checks} />
                        </>
                    )}
                </Fact>
                <Fact icon="analyze" off={reviewers.length === 0}>
                    {reviewers.length === 0 ? (
                        'No other agent reviews it'
                    ) : (
                        <>
                            Reviewed by other agents
                            <Chips of={reviewers} />
                        </>
                    )}
                </Fact>
                <Fact icon="guard" off={!security}>
                    {security ? 'Gone through against your security lists' : 'No security check by itself'}
                </Fact>
                <Fact icon="people">And nothing is delivered until a person approves it</Fact>
                {first.of > 0 && (
                    <Fact icon="metrics">
                        {first.passed} of {count(first.of, 'first attempt')} passed the checks so far.{' '}
                        {count(delivered, 'change')} delivered, {sent_back.toLocaleString('en-US')} sent back.
                    </Fact>
                )}
            </ul>
            <More href="/rule-sets">Change what checks it</More>
        </>
    );
}

/** One thing an agent has, or doesn't. */
function Fact({ icon, off = false, children }: { icon: IconName; off?: boolean; children: ReactNode }) {
    return (
        <li className={`flex gap-3 ${off ? 'text-muted' : ''}`}>
            <span
                className={`flex size-7 shrink-0 items-center justify-center rounded-md ${off ? 'bg-paper text-muted' : 'bg-tint text-sign'}`}
            >
                <Icon name={icon} className="size-4" />
            </span>
            <span className="min-w-0 pt-1">{children}</span>
        </li>
    );
}

/** The first of a list, and how many more there are. */
function Chips({ of, most = 12 }: { of: string[]; most?: number }) {
    return (
        <span className="mt-1.5 flex flex-wrap gap-1.5">
            {of.slice(0, most).map((one) => (
                <code key={one} className="rounded bg-paper px-2 py-0.5 text-xs break-all text-ink">
                    {one}
                </code>
            ))}
            {of.length > most && (
                <span className="py-0.5 text-xs text-muted">and {(of.length - most).toLocaleString('en-US')} more</span>
            )}
        </span>
    );
}

function To({ href, children }: { href: string; children: ReactNode }) {
    const { to } = useChoice();
    return (
        <Link href={to(href)} className="font-medium text-sign hover:underline">
            {children}
        </Link>
    );
}

function More({ href, children }: { href: string; children: ReactNode }) {
    return (
        <p className="mt-5 text-sm">
            <To href={href}>{children}</To>
        </p>
    );
}

/** What a program said, as it said it. */
export function Problem({ text }: { text: string }) {
    return <p className="mt-1 font-mono text-xs break-words whitespace-pre-wrap text-muted">{text}</p>;
}
