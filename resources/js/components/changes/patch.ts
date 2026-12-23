/** Reads the Git patch a person approves, so that it can be shown as files and lines. */

export interface Part {
    text: string;
    changed: boolean;
}

export interface DiffLine {
    op: ' ' | '+' | '-';
    text: string;
    before: number | null;
    after: number | null;
    /** The line's parts, when it replaces another line much like it. */
    words?: Part[];
    noNewline?: boolean;
    /** Whether the attempt before didn't add or remove this line here. */
    fresh?: boolean;
}

/** How a file's change compares with the one the attempt before made to it. */
export interface Since {
    /** `new` when the attempt before left the file alone. */
    state: 'same' | 'changed' | 'new';
    /** Lines this attempt adds or removes and the one before didn't. */
    fresh: number;
    /** Lines the attempt before added or removed and this one doesn't. */
    gone: number;
}

export interface Hunk {
    /** What Git found above these lines, such as the function they are in. */
    around: string;
    /** Unchanged lines left out since the lines shown before. */
    skipped: number;
    lines: DiffLine[];
}

export interface DiffFile {
    path: string;
    kind: 'added' | 'modified' | 'deleted';
    /** What the change does besides its lines, in words. */
    notes: string[];
    hunks: Hunk[];
    added: number;
    removed: number;
    /** Lines of the patch this reader doesn't know. They are shown as they are. */
    unread: string[];
    /** The file's own part of the patch, as Git wrote it. */
    raw: string;
    since?: Since;
}

const ENDS_EARLY = 'The change ends early here.';

export function readPatch(patch: string): DiffFile[] {
    const all = patch.split('\n');
    if (all[all.length - 1] === '') all.pop();
    const files: DiffFile[] = [];
    let at = 0;
    while (at < all.length) {
        const file = blank();
        const start = at;
        if (all[at].startsWith('diff --git ')) {
            file.path = pathOf(all[at].slice('diff --git '.length));
            at += 1;
        }
        files.push(file);
        at = readFile(all, at, file);
        file.raw = all.slice(start, at).join('\n');
    }
    return files;
}

const blank = (): DiffFile => ({
    path: '',
    kind: 'modified',
    notes: [],
    hunks: [],
    added: 0,
    removed: 0,
    unread: [],
    raw: '',
});

function readFile(all: string[], start: number, file: DiffFile): number {
    let at = start;
    let oldMode = '';
    let reached = 1;
    while (at < all.length && !all[at].startsWith('diff --git ')) {
        const line = all[at];
        const hunk = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@ ?(.*)$/.exec(line);
        at += 1;
        if (hunk) {
            const [before, lines, after, added] = [hunk[1], hunk[2] ?? '1', hunk[3], hunk[4] ?? '1'].map(Number);
            const one: Hunk = { around: hunk[5], skipped: Math.max(0, before - reached), lines: [] };
            at = readHunk(all, at, file, one, { before, after, old: lines, new: added });
            file.hunks.push(one);
            reached = before + lines;
        } else if (line === 'GIT binary patch' || /^Binary files .* differ$/.test(line)) {
            file.notes.push('Not text, so its lines can’t be shown');
            while (at < all.length && !all[at].startsWith('diff --git ')) at += 1;
        } else if (line.startsWith('new file mode ')) {
            file.kind = 'added';
            noteMode(file, line.slice(-6));
        } else if (line.startsWith('deleted file mode ')) {
            file.kind = 'deleted';
        } else if (line.startsWith('old mode ')) {
            oldMode = line.slice(-6);
        } else if (line.startsWith('new mode ')) {
            const mode = line.slice(-6);
            if (oldMode === '100755' && mode === '100644') file.notes.push('Can no longer be run as a program');
            else noteMode(file, mode);
        } else if (!/^(index [0-9a-f]+\.\.[0-9a-f]+( \d{6})?|(---|\+\+\+) .*)$/.test(line)) {
            file.unread.push(line);
        }
    }
    if (file.hunks.length === 0 && file.kind !== 'modified' && file.notes.length === 0) file.notes.push('Empty');
    return at;
}

function noteMode(file: DiffFile, mode: string) {
    if (mode === '100755') file.notes.push('Can now be run as a program');
    else if (mode === '120000') file.notes.push('A link to another file');
    else if (mode === '160000') file.notes.push('Another repository, at one commit');
    else if (mode !== '100644') file.notes.push(`File mode ${mode}`);
}

/** Reads as many lines as the hunk's header counts, so that no line can pass for a header. */
function readHunk(
    all: string[],
    start: number,
    file: DiffFile,
    hunk: Hunk,
    left: { before: number; after: number; old: number; new: number },
): number {
    let at = start;
    while (left.old > 0 || left.new > 0 || all[at]?.startsWith('\\')) {
        const line = all[at];
        const op = line === '' ? ' ' : line?.[0];
        if (op === '\\') {
            const last = hunk.lines[hunk.lines.length - 1];
            if (last) last.noNewline = true;
        } else if (op === '+' || op === '-' || op === ' ') {
            const text = line.slice(1);
            hunk.lines.push({
                op,
                text,
                before: op === '+' ? null : left.before++,
                after: op === '-' ? null : left.after++,
            });
            if (op !== '+') left.old -= 1;
            if (op !== '-') left.new -= 1;
            if (op === '+') file.added += 1;
            if (op === '-') file.removed += 1;
        } else {
            file.unread.push(ENDS_EARLY);
            break;
        }
        at += 1;
    }
    return at;
}

/** The lines, with the words that changed marked in each one that replaces another. */
export function marked(lines: DiffLine[]): DiffLine[] {
    const out = lines.map((line) => ({ ...line }));
    let at = 0;
    while (at < out.length) {
        const start = at;
        while (out[at]?.op === '-') at += 1;
        const middle = at;
        while (out[at]?.op === '+') at += 1;
        for (let i = 0; i < Math.min(middle - start, at - middle); i += 1) {
            const [before, after] = [out[start + i], out[middle + i]];
            [before.words, after.words] = words(before.text, after.text);
        }
        if (at === start) at += 1;
    }
    return out;
}

/** Longer lines are shown without marking their words. */
const MOST_TOKENS = 400;

/** Both lines in parts, with the ones that differ marked, unless they have little in common. */
export function words(before: string, after: string): [Part[], Part[]] {
    const split = (text: string) => text.match(/[\p{L}\p{N}_]+|\s+|[^\p{L}\p{N}_\s]/gu) ?? [];
    const [old, now] = [split(before), split(after)];
    const whole = (text: string): Part[] => [{ text, changed: false }];
    if (old.length > MOST_TOKENS || now.length > MOST_TOKENS) return [whole(before), whole(after)];

    const common = Array.from({ length: old.length + 1 }, () => Array.from(now, () => 0).concat(0));
    for (let i = old.length - 1; i >= 0; i -= 1) {
        for (let j = now.length - 1; j >= 0; j -= 1) {
            common[i][j] = old[i] === now[j] ? common[i + 1][j + 1] + 1 : Math.max(common[i + 1][j], common[i][j + 1]);
        }
    }
    const [left, right]: [Part[], Part[]] = [[], []];
    const add = (parts: Part[], text: string, changed: boolean) => {
        const last = parts[parts.length - 1];
        if (last?.changed === changed) last.text += text;
        else parts.push({ text, changed });
    };
    let [i, j, same] = [0, 0, 0];
    while (i < old.length || j < now.length) {
        if (i < old.length && j < now.length && old[i] === now[j]) {
            if (/[\p{L}\p{N}_]/u.test(old[i])) same += old[i].length;
            add(left, old[i++], false);
            add(right, now[j++], false);
        } else if (j >= now.length || (i < old.length && common[i + 1][j] >= common[i][j + 1])) {
            add(left, old[i++], true);
        } else {
            add(right, now[j++], true);
        }
    }
    const letters = (text: string) => text.replace(/[^\p{L}\p{N}_]/gu, '').length;
    const alike = same * 2 >= Math.min(letters(before), letters(after));
    return alike ? [left, right] : [whole(before), whole(after)];
}

/** Lines changed together, and the lines of the source they stand for. */
interface Block {
    from: number;
    /** The first line of the source after them. */
    to: number;
    added: DiffLine[];
}

/**
 * This attempt's files compared with the ones of the attempt before, whose change starts
 * from the same source, and the files only that one changed.
 *
 * A file is the same only if Git wrote the very same change for it. A line counts as known
 * only if the attempt before changed it in the same place, so in doubt it is new.
 */
export function since(now: DiffFile[], before: DiffFile[]): { files: DiffFile[]; dropped: string[] } {
    const known = new Map(before.map((file) => [file.path, file]));
    const files = now.map((file): DiffFile => {
        const old = known.get(file.path);
        if (!old) return { ...file, since: { state: 'new', fresh: 0, gone: 0 } };
        if (old.raw === file.raw) return { ...file, since: { state: 'same', fresh: 0, gone: 0 } };
        return compareLines(file, old);
    });
    const kept = new Set(now.map((file) => file.path));
    return { files, dropped: before.filter((file) => !kept.has(file.path)).map((file) => file.path) };
}

function compareLines(file: DiffFile, old: DiffFile): DiffFile {
    const removed = new Set(
        old.hunks.flatMap((hunk) => hunk.lines.filter((line) => line.op === '-').map((line) => line.before)),
    );
    const left = blocksOf(old);
    const known = new Set<DiffLine>();
    for (const block of blocksOf(file)) {
        const near = left.filter((one) => one.from <= block.to && block.from <= one.to);
        const [mine, theirs] = inCommon(
            block.added,
            near.flatMap((one) => one.added),
        );
        mine.forEach((line) => known.add(line));
        // Each line of the attempt before answers for one line only.
        near.forEach((one) => (one.added = one.added.filter((line) => !theirs.has(line))));
    }
    let [fresh, kept] = [0, 0];
    const hunks = file.hunks.map((hunk) => ({
        ...hunk,
        lines: hunk.lines.map((line) => {
            if (line.op === ' ') return line;
            if (line.op === '-' ? removed.has(line.before) : known.has(line)) {
                kept += 1;
                return line;
            }
            fresh += 1;
            return { ...line, fresh: true };
        }),
    }));
    return { ...file, hunks, since: { state: 'changed', fresh, gone: old.added + old.removed - kept } };
}

function blocksOf(file: DiffFile): Block[] {
    const blocks: Block[] = [];
    for (const hunk of file.hunks) {
        let next = hunk.lines.find((line) => line.before !== null)?.before ?? 1;
        let block: Block | null = null;
        for (const line of hunk.lines) {
            if (line.op === ' ') {
                block = null;
            } else {
                if (!block) blocks.push((block = { from: next, to: next, added: [] }));
                if (line.op === '+') block.added.push(line);
                else block.to = next + 1;
            }
            if (line.op !== '+') next += 1;
        }
    }
    return blocks;
}

/** Comparing more lines than this with as many others would hold the page up. */
const MOST_PAIRS = 4_000_000;

/** The lines both lists have in the same order: those of the first, and those of the second. */
function inCommon(now: DiffLine[], old: DiffLine[]): [Set<DiffLine>, Set<DiffLine>] {
    const same = (a: DiffLine, b: DiffLine) => a.text === b.text && a.noNewline === b.noNewline;
    const [mine, theirs] = [new Set<DiffLine>(), new Set<DiffLine>()];
    const match = (a: DiffLine, b: DiffLine) => {
        mine.add(a);
        theirs.add(b);
    };
    let start = 0;
    let [end, stop] = [now.length, old.length];
    while (start < Math.min(end, stop) && same(now[start], old[start])) {
        match(now[start], old[start]);
        start += 1;
    }
    while (end > start && stop > start && same(now[end - 1], old[stop - 1])) match(now[--end], old[--stop]);
    const [rows, columns] = [end - start, stop - start];
    if (rows * columns === 0 || rows * columns > MOST_PAIRS) return [mine, theirs];

    const wide = columns + 1;
    const common = new Uint32Array((rows + 1) * wide);
    for (let i = rows - 1; i >= 0; i -= 1) {
        for (let j = columns - 1; j >= 0; j -= 1) {
            common[i * wide + j] = same(now[start + i], old[start + j])
                ? common[(i + 1) * wide + j + 1] + 1
                : Math.max(common[(i + 1) * wide + j], common[i * wide + j + 1]);
        }
    }
    let [i, j] = [0, 0];
    while (i < rows && j < columns) {
        if (same(now[start + i], old[start + j])) match(now[start + i++], old[start + j++]);
        else if (common[(i + 1) * wide + j] >= common[i * wide + j + 1]) i += 1;
        else j += 1;
    }
    return [mine, theirs];
}

/** Characters that show nothing, or change the order text is shown in. As in the trust core's `ticket.rs`. */
const HIDDEN: [number, number][] = [
    [0x00, 0x08],
    [0x0b, 0x1f],
    [0x7f, 0x9f],
    [0xad, 0xad],
    [0x34f, 0x34f],
    [0x61c, 0x61c],
    [0x115f, 0x1160],
    [0x17b4, 0x17b5],
    [0x180b, 0x180f],
    [0x200b, 0x200f],
    [0x2028, 0x202e],
    [0x2060, 0x206f],
    [0x3164, 0x3164],
    [0xfe00, 0xfe0f],
    [0xfeff, 0xfeff],
    [0xffa0, 0xffa0],
    [0xfff9, 0xfffb],
    [0x1d173, 0x1d17a],
    [0xe0000, 0xe01ef],
];

export type Seen = { text: string; hidden?: undefined } | { hidden: string; text?: undefined };

/** Text with its hidden characters named, so that a line can't look like something it isn't. */
export function seen(text: string): Seen[] {
    const parts: Seen[] = [];
    let plain = '';
    for (const char of text) {
        const code = char.codePointAt(0)!;
        if (code >= 0x20 && code < 0x7f) plain += char;
        else if (!HIDDEN.some(([from, to]) => code >= from && code <= to)) plain += char;
        else {
            if (plain) parts.push({ text: plain });
            plain = '';
            parts.push({ hidden: `U+${code.toString(16).toUpperCase().padStart(4, '0')}` });
        }
    }
    if (plain) parts.push({ text: plain });
    return parts;
}

/** The path both sides of `diff --git` name. Renames are never in a patch, so they are the same. */
function pathOf(names: string): string {
    if (names.startsWith('"')) {
        const first = /^"((?:[^"\\]|\\.)*)"/.exec(names);
        return first ? unquote(first[1]).slice(2) : names;
    }
    return names.slice((names.length - 1) / 2 + 3);
}

/** A name as Git quotes it: C escapes, and bytes in octal. */
function unquote(name: string): string {
    const letters: Record<string, number> = { a: 7, b: 8, t: 9, n: 10, v: 11, f: 12, r: 13 };
    const bytes: number[] = [];
    for (const [, octal, escaped, plain] of name.matchAll(/\\([0-7]{3})|\\(.)|([^\\]+)/gsu)) {
        if (octal) bytes.push(parseInt(octal, 8));
        else if (escaped && escaped in letters) bytes.push(letters[escaped]);
        else bytes.push(...new TextEncoder().encode(escaped ?? plain));
    }
    return new TextDecoder().decode(new Uint8Array(bytes));
}

export type Group = 'code' | 'tests' | 'docs' | 'generated';

/** Where a file is listed. Only its place on the page depends on this. */
export function groupOf(path: string): Group {
    const name = path.slice(path.lastIndexOf('/') + 1);
    if (/(^|[-.])lock(\.\w+)?$|^(go\.sum|npm-shrinkwrap\.json)$/i.test(name) || /\.min\.\w+$/.test(name)) {
        return 'generated';
    }
    if (/(^|\/)(tests?|specs?|__tests__)\//i.test(path) || /([._-](test|spec)\.\w+$)|^test_/i.test(name))
        return 'tests';
    if (/\.(md|mdx|rst|adoc|txt)$/i.test(name)) return 'docs';
    return 'code';
}
