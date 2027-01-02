import { Fragment, useEffect, useMemo, useState } from 'react';

import type { AttemptBefore, GuidePlace, ShownGuide } from '../../types';
import { asRead } from '../harness/shorter';
import type { Shortened } from '../harness/types';
import { Icon } from '../icons';
import { type Note, NoteCount, Notes } from './Findings';
import Guide from './Guide';
import SinceLast, { SinceBadge } from './SinceLast';
import { Text } from './Text';
import { type DiffFile, type DiffLine, type Group, type Hunk, groupOf, marked, readPatch, since } from './patch';

const groups: { key: Group; title: string }[] = [
    { key: 'code', title: 'Code' },
    { key: 'tests', title: 'Tests' },
    { key: 'docs', title: 'Text' },
    { key: 'generated', title: 'Written by tools' },
];

const kinds = { added: 'New', modified: 'Changed', deleted: 'Deleted' } as const;

/** How many lines open by themselves, so that a very large change still opens fast. */
const OPEN_LINES = 1500;

const size = (file: DiffFile) => file.hunks.reduce((sum, hunk) => sum + hunk.lines.length, 0);
const count = (number: number, one: string) => `${number.toLocaleString()} ${one}${number === 1 ? '' : 's'}`;

/** The change a person approves: which files, and what happens to each line. */
export default function Changes({
    patch,
    files: plain,
    hash,
    guide,
    before,
    notes,
    place,
    shortened = null,
}: {
    patch: string;
    /** `patch`, read. */
    files: DiffFile[];
    hash: string | null;
    guide: ShownGuide | null;
    /** The last attempt at this change, if this isn't the first. */
    before: AttemptBefore | null;
    notes: Note[];
    /** Where another part of the page asks to go. A new object goes there again. */
    place: { at: GuidePlace } | null;
    /** What became of the file the run was to shorten. Its old text, only moved, stays closed. */
    shortened?: Shortened | null;
}) {
    const { files, dropped } = useMemo(() => {
        const compared = before ? since(plain, readPatch(before.patch)) : { files: plain, dropped: [] };
        return {
            files: asRead(compared.files, shortened)
                .map((file) => ({ file, group: groupOf(file.path) }))
                .sort((a, b) => order(a.group) - order(b.group)),
            dropped: compared.dropped,
        };
    }, [plain, before?.patch]);
    const same = files.filter(({ file }) => file.since?.state === 'same').map(({ file }) => file.path);
    const { read, mark } = useRead(hash, before?.hash ?? null, same);
    const [only, setOnly] = useState(false);
    const about = (path: string) => notes.filter((note) => note.path === path);
    const [raw, setRaw] = useState(false);
    const [folded, setFolded] = useState<Record<string, boolean>>(() => {
        let room = OPEN_LINES;
        return Object.fromEntries(
            files.map(({ file, group }) => {
                const known = file.since?.state === 'same' && about(file.path).length === 0;
                const moved = shortened?.kept_whole && file.path === shortened.kept;
                const fits = group !== 'generated' && !known && !moved && size(file) <= room;
                if (fits) room -= size(file);
                return [file.path, !fits];
            }),
        );
    });
    const fold = (path: string, closed: boolean) => setFolded((now) => ({ ...now, [path]: closed }));

    /** Opens a file at a line, or at its start when the line isn't one of those shown. */
    const goTo = ({ path, line }: GuidePlace) => {
        const index = files.findIndex(({ file }) => file.path === path);
        if (index < 0) return null;
        return () => {
            setRaw(false);
            setOnly(false);
            fold(path, false);
            requestAnimationFrame(() => {
                const at = line ? document.getElementById(`file-${index}-${line}`) : null;
                const calm = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
                const behavior = calm ? 'auto' : 'smooth';
                if (at) at.scrollIntoView({ block: 'center', behavior });
                else document.getElementById(`file-${index}`)?.scrollIntoView({ behavior });
                at?.animate?.([{ backgroundColor: 'var(--color-amber)' }, {}], { duration: 1600 });
            });
        };
    };

    useEffect(() => {
        if (place) goTo(place.at)?.();
    }, [place]);

    const shown = files.filter(({ file }) => !only || file.since?.state !== 'same');
    const added = files.reduce((sum, { file }) => sum + file.added, 0);
    const removed = files.reduce((sum, { file }) => sum + file.removed, 0);
    const done = files.filter(({ file }) => read.includes(file.path)).length;
    const most = Math.max(1, ...files.map(({ file }) => file.added + file.removed));
    const beside = files.length > 4;

    return (
        <section id="changes" aria-labelledby="changes-title" className="mb-8 scroll-mt-20 lg:scroll-mt-6">
            <div className="mb-3 flex flex-wrap items-center gap-x-4 gap-y-2">
                <h2 id="changes-title" className="text-lg font-semibold">
                    What changed
                </h2>
                <p className="text-sm text-muted tabular-nums">
                    {count(files.length, 'file')} · {count(added, 'line')} added · {removed.toLocaleString()} removed
                </p>
                <button
                    type="button"
                    aria-pressed={raw}
                    onClick={() => setRaw(!raw)}
                    className="ml-auto rounded-lg border border-rule bg-white px-3 py-1.5 text-sm hover:bg-tint"
                >
                    {raw ? 'Easy view' : 'Git’s own text'}
                </button>
            </div>

            {guide && <Guide shown={guide} goTo={goTo} />}

            {before && (
                <SinceLast
                    number={before.number}
                    files={files.map(({ file }) => file)}
                    dropped={dropped}
                    only={only}
                    setOnly={setOnly}
                />
            )}

            {raw ? (
                <pre className="overflow-x-auto rounded-xl border border-rule bg-white p-4 font-mono text-xs leading-5">
                    {patch.split('\n').map((line, index) => (
                        <div key={index}>{line ? <Text text={line} /> : ' '}</div>
                    ))}
                </pre>
            ) : (
                <div className={beside ? 'gap-4 xl:grid xl:grid-cols-[16rem_minmax(0,1fr)] xl:items-start' : ''}>
                    <nav
                        aria-label="Changed files"
                        className={`mb-4 rounded-xl border border-rule bg-white p-3 shadow-sm ${beside ? 'max-h-96 overflow-y-auto xl:sticky xl:top-6 xl:mb-0 xl:max-h-[calc(100vh-3rem)]' : ''}`}
                    >
                        <div className="mb-2 flex items-center gap-3 px-2">
                            <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-tint" aria-hidden="true">
                                <div
                                    className="h-full rounded-full bg-sign transition-[width]"
                                    style={{ width: `${(done / files.length) * 100}%` }}
                                />
                            </div>
                            <p className="text-xs text-muted tabular-nums" role="status">
                                {done} of {files.length} read
                            </p>
                        </div>
                        {groups.map(({ key, title }) => {
                            const own = shown.filter(({ group }) => group === key);
                            if (own.length === 0) return null;
                            return (
                                <div key={key} className="mt-2">
                                    <h3 className="px-2 text-xs font-medium text-muted">{title}</h3>
                                    <ul>
                                        {own.map(({ file }) => (
                                            <li key={file.path}>
                                                <FileRow
                                                    file={file}
                                                    to={files.findIndex((one) => one.file === file)}
                                                    read={read.includes(file.path)}
                                                    most={most}
                                                    narrow={beside}
                                                    notes={about(file.path)}
                                                    open={() => fold(file.path, false)}
                                                />
                                            </li>
                                        ))}
                                    </ul>
                                </div>
                            );
                        })}
                    </nav>
                    <div className="min-w-0 space-y-4">
                        {shown.map(({ file }) => (
                            <FileCard
                                key={file.path}
                                id={`file-${files.findIndex((one) => one.file === file)}`}
                                file={file}
                                notes={about(file.path)}
                                before={before?.number ?? 0}
                                read={read.includes(file.path)}
                                folded={folded[file.path] ?? false}
                                fold={(closed) => fold(file.path, closed)}
                                mark={(is) => {
                                    mark(file.path, is);
                                    fold(file.path, is);
                                }}
                            />
                        ))}
                    </div>
                </div>
            )}
        </section>
    );
}

const order = (group: Group) => groups.findIndex(({ key }) => key === group);

/**
 * Which files this browser's reader ticked off, for this exact change. It is a reading aid, not an approval.
 * A file they read in the attempt before stays ticked while its change is exactly the same.
 */
function useRead(hash: string | null, before: string | null, same: string[]) {
    const key = `tollgate:read:${hash}`;
    const [read, setRead] = useState<string[]>([]);
    useEffect(() => {
        const stored = (of: string) => JSON.parse(localStorage.getItem(of) ?? 'null') as string[] | null;
        try {
            const own = stored(key);
            const kept = own ?? (stored(`tollgate:read:${before}`) ?? []).filter((path) => same.includes(path));
            setRead(kept);
            if (!own && hash && kept.length > 0) localStorage.setItem(key, JSON.stringify(kept));
        } catch {
            setRead([]);
        }
    }, [key]);
    const mark = (path: string, is: boolean) => {
        const next = is ? [...read, path] : read.filter((one) => one !== path);
        setRead(next);
        try {
            if (hash) localStorage.setItem(key, JSON.stringify(next));
        } catch {
            // Without storage, the ticks last as long as the page.
        }
    };
    return { read, mark };
}

function Path({ path }: { path: string }) {
    const cut = path.lastIndexOf('/') + 1;
    return (
        <>
            <span className="text-muted">
                <Text text={path.slice(0, cut)} />
            </span>
            <span className="font-medium">
                <Text text={path.slice(cut)} />
            </span>
        </>
    );
}

/** The lines a file gains and loses, as long as its share of the largest one. */
function Size({ file, most }: { file: DiffFile; most: number }) {
    const share = (lines: number) => `${Math.max(lines > 0 ? 4 : 0, (lines / most) * 100)}%`;
    return (
        <span className="flex h-1.5 w-20 shrink-0 gap-0.5" aria-hidden="true">
            <span className="rounded-full bg-sign" style={{ width: share(file.added) }} />
            <span className="rounded-full bg-stop" style={{ width: share(file.removed) }} />
        </span>
    );
}

function Counts({ file }: { file: DiffFile }) {
    if (file.added + file.removed === 0) return null;
    return (
        <span className="shrink-0 font-mono text-xs tabular-nums">
            <span className="text-sign">
                <span className="sr-only">Added </span>+{file.added}
            </span>{' '}
            <span className="text-stop">
                <span className="sr-only">Removed </span>−{file.removed}
            </span>
        </span>
    );
}

function FileRow({
    file,
    to,
    read,
    most,
    narrow,
    notes,
    open,
}: {
    file: DiffFile;
    to: number;
    read: boolean;
    most: number;
    narrow: boolean;
    notes: Note[];
    open: () => void;
}) {
    const cut = file.path.lastIndexOf('/') + 1;
    return (
        <a
            href={`#file-${to}`}
            onClick={open}
            title={file.path}
            className="flex min-h-9 items-center gap-2 rounded-lg px-2 py-1 text-sm hover:bg-tint"
        >
            <span
                className={`flex size-4 shrink-0 items-center justify-center rounded-full ${read ? 'bg-sign text-white' : 'border border-rule'}`}
            >
                {read && <Icon name="check" className="size-3" />}
                {read && <span className="sr-only">Read</span>}
            </span>
            {narrow ? (
                <span className="min-w-0 flex-1 leading-4">
                    <span className="block truncate">
                        <Text text={file.path.slice(cut)} />
                    </span>
                    {cut > 0 && (
                        <span className="block truncate text-xs text-muted">
                            <Text text={file.path.slice(0, cut)} />
                        </span>
                    )}
                </span>
            ) : (
                <span className="min-w-0 flex-1 [overflow-wrap:anywhere]">
                    <Path path={file.path} />
                </span>
            )}
            {(file.since?.state === 'changed' || file.since?.state === 'new') && (
                <span className="size-2.5 shrink-0 rounded-full bg-amber" title="New since the last attempt">
                    <span className="sr-only">New since the last attempt</span>
                </span>
            )}
            <NoteCount notes={notes} />
            {file.kind !== 'modified' && <Kind kind={file.kind} />}
            <Counts file={file} />
            <span className={narrow ? 'hidden' : 'hidden sm:block'}>
                <Size file={file} most={most} />
            </span>
        </a>
    );
}

function Kind({ kind }: { kind: DiffFile['kind'] }) {
    return (
        <span
            className={`shrink-0 rounded-full px-2 py-0.5 text-xs font-medium ${kind === 'deleted' ? 'bg-stop/10 text-stop' : 'bg-tint text-sign-deep'}`}
        >
            {kinds[kind]}
        </span>
    );
}

function FileCard({
    id,
    file,
    notes,
    before,
    read,
    folded,
    fold,
    mark,
}: {
    id: string;
    file: DiffFile;
    notes: Note[];
    /** The last attempt's number, where there is one. */
    before: number;
    read: boolean;
    folded: boolean;
    fold: (closed: boolean) => void;
    mark: (read: boolean) => void;
}) {
    const lines = size(file);
    // A file that mixes line endings shows them; one that keeps a single kind doesn't.
    const ends = useMemo(() => {
        const all = file.hunks.flatMap((hunk) => hunk.lines);
        const windows = all.filter((line) => line.text.endsWith('\r')).length;
        return windows > 0 && windows < all.length;
    }, [file]);
    // A finding about a line that isn't shown stands above the lines.
    const placed = useMemo(() => {
        const lines = new Set(file.hunks.flatMap((hunk) => hunk.lines.map((line) => line.after)));
        return notes.filter((note) => note.line !== null && lines.has(note.line));
    }, [file, notes]);
    const loose = notes.filter((note) => folded || !placed.includes(note));
    return (
        <article id={id} className="scroll-mt-20 rounded-xl border border-rule bg-white shadow-sm lg:scroll-mt-4">
            <header className="flex flex-wrap items-center gap-x-3 gap-y-1 px-3 py-2">
                <h3 className="min-w-0 flex-1 basis-48 text-sm">
                    <button
                        type="button"
                        aria-expanded={!folded}
                        onClick={() => fold(!folded)}
                        className="flex min-h-8 w-full items-center gap-2 text-left"
                    >
                        <Icon
                            name="arrow"
                            className={`size-4 shrink-0 text-muted transition-transform ${folded ? '' : 'rotate-90'}`}
                        />
                        <span className="min-w-0 [overflow-wrap:anywhere]">
                            {file.path ? <Path path={file.path} /> : 'Lines Tollgate couldn’t place'}
                        </span>
                    </button>
                </h3>
                <SinceBadge since={file.since} number={before} />
                {file.kind !== 'modified' && <Kind kind={file.kind} />}
                <Counts file={file} />
                <label className="flex min-h-8 cursor-pointer items-center gap-2 text-sm">
                    <input
                        type="checkbox"
                        checked={read}
                        onChange={(event) => mark(event.target.checked)}
                        className="size-4 accent-sign"
                    />
                    Read<span className="sr-only"> {file.path}</span>
                </label>
            </header>
            {(file.notes.length > 0 || file.unread.length > 0) && (
                <div className="border-t border-rule px-4 py-2 text-sm">
                    {file.notes.map((note) => (
                        <p key={note} className="text-muted">
                            {note}
                        </p>
                    ))}
                    {file.unread.length > 0 && (
                        <pre className="font-mono text-xs whitespace-pre-wrap text-stop">
                            <Text text={file.unread.join('\n')} />
                        </pre>
                    )}
                </div>
            )}
            {loose.length > 0 && <Notes notes={loose} loose />}
            {folded && lines > 0 && (
                <button
                    type="button"
                    onClick={() => fold(false)}
                    className="w-full rounded-b-xl border-t border-rule px-4 py-2 text-left text-sm text-sign hover:bg-tint"
                >
                    Show {count(lines, 'line')}
                </button>
            )}
            {!folded && lines > 0 && (
                <div className="overflow-hidden rounded-b-xl border-t border-rule pb-1 font-mono text-[13px] leading-6">
                    {file.hunks.map((hunk, index) => (
                        <HunkLines key={index} id={id} hunk={hunk} ends={ends} notes={placed} />
                    ))}
                </div>
            )}
        </article>
    );
}

function HunkLines({ id, hunk, ends, notes }: { id: string; hunk: Hunk; ends: boolean; notes: Note[] }) {
    const lines = useMemo(() => marked(hunk.lines), [hunk]);
    return (
        <>
            {(hunk.skipped > 0 || hunk.around) && (
                <div className="flex flex-wrap gap-x-3 bg-paper px-3 font-sans text-xs leading-7 text-muted">
                    {hunk.skipped > 0 && <span>{count(hunk.skipped, 'line')} unchanged</span>}
                    {hunk.around && (
                        <span className="min-w-0 truncate font-mono">
                            <Text text={hunk.around} />
                        </span>
                    )}
                </div>
            )}
            {lines.map((line, index) => {
                const here = line.after ? notes.filter((note) => note.line === line.after) : [];
                return (
                    <Fragment key={index}>
                        <Line id={line.after ? `${id}-${line.after}` : undefined} line={line} ends={ends} />
                        {here.length > 0 && <Notes notes={here} />}
                    </Fragment>
                );
            })}
        </>
    );
}

const looks = {
    '+': { row: 'bg-sign/[0.07]', edge: 'border-sign', sign: 'text-sign', word: 'bg-sign/20', says: 'Added: ' },
    '-': { row: 'bg-stop/[0.07]', edge: 'border-stop', sign: 'text-stop', word: 'bg-stop/20', says: 'Removed: ' },
    ' ': { row: '', edge: 'border-transparent', sign: '', word: '', says: '' },
} as const;

function Line({ id, line, ends }: { id?: string; line: DiffLine; ends: boolean }) {
    const look = looks[line.op];
    const number = 'w-9 shrink-0 pr-2 text-right text-[11px] text-muted tabular-nums select-none sm:w-11';
    const tidy = (text: string) => (ends ? text : text.replace(/\r$/, ''));
    return (
        <div
            id={id}
            className={`flex border-l-4 ${look.edge} ${look.row} ${line.fresh ? 'shadow-[inset_-4px_0_0_var(--color-amber)]' : ''}`}
        >
            <span className={`hidden sm:block ${number}`} aria-hidden="true">
                {line.before}
            </span>
            <span className={number} aria-hidden="true">
                <span className="sm:hidden">{line.after ?? line.before}</span>
                <span className="hidden sm:inline">{line.after}</span>
            </span>
            <span className={`w-5 shrink-0 text-center font-semibold select-none ${look.sign}`} aria-hidden="true">
                {line.op === '-' ? '−' : line.op}
            </span>
            <span className="min-w-0 flex-1 pr-3 [overflow-wrap:anywhere] whitespace-pre-wrap [tab-size:4]">
                {look.says && (
                    <span className="sr-only select-none">
                        {line.fresh && 'New since the last attempt. '}
                        {look.says}
                    </span>
                )}
                {line.words ? (
                    line.words.map((part, index) =>
                        part.changed ? (
                            <mark key={index} className={`rounded-sm text-ink ${look.word}`}>
                                <Text text={tidy(part.text)} />
                            </mark>
                        ) : (
                            <Text key={index} text={tidy(part.text)} />
                        ),
                    )
                ) : (
                    <Text text={tidy(line.text)} />
                )}
                {line.noNewline && (
                    <span className="ml-2 font-sans text-xs text-muted select-none">no line break at the end</span>
                )}
            </span>
        </div>
    );
}
