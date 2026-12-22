import { expect, test } from 'vite-plus/test';

import { groupOf, marked, readPatch, seen, words } from './patch';

const modified = `diff --git a/src/fees.js b/src/fees.js
index a0bd9bb..07aebf7 100644
--- a/src/fees.js
+++ b/src/fees.js
@@ -3,4 +3,5 @@ const DAY = 24 * 60;
 /** What a day costs, in cents. */
-export const RATE = 1200;
+export const RATE = 1300;
+export const FREE = 10;
 
 export function days() {
@@ -20,2 +21,1 @@
 }
--- not a header, a removed line
`;

test('reads files, line numbers and counts', () => {
    const [file, ...others] = readPatch(modified);
    expect(others).toEqual([]);
    expect(file).toMatchObject({ path: 'src/fees.js', kind: 'modified', added: 2, removed: 2, notes: [], unread: [] });
    expect(file.hunks.map((hunk) => [hunk.around, hunk.skipped])).toEqual([
        ['const DAY = 24 * 60;', 2],
        ['', 13],
    ]);
    expect(file.hunks[0].lines.map((line) => [line.op, line.before, line.after])).toEqual([
        [' ', 3, 3],
        ['-', 4, null],
        ['+', null, 4],
        ['+', null, 5],
        [' ', 5, 6],
        [' ', 6, 7],
    ]);
    // A removed line that starts with "-- " looks like a header, and must not be taken for one.
    expect(file.hunks[1].lines[1]).toMatchObject({ op: '-', text: '-- not a header, a removed line' });
});

test('a line that looks like the start of another file stays in its file', () => {
    const files = readPatch(
        'diff --git a/a.txt b/a.txt\nnew file mode 100644\nindex 0..1\n--- /dev/null\n+++ b/a.txt\n@@ -0,0 +1,2 @@\n+diff --git a/x b/x\n+@@ -1 +1 @@\n',
    );
    expect(files).toHaveLength(1);
    expect(files[0].hunks[0].lines).toHaveLength(2);
    expect(files[0]).toMatchObject({ kind: 'added', added: 2, removed: 0 });
});

test('says what a change does besides its lines', () => {
    const files = readPatch(
        [
            'diff --git a/run.sh b/run.sh',
            'old mode 100644',
            'new mode 100755',
            'diff --git a/link b/link',
            'new file mode 120000',
            'index 0..1',
            '--- /dev/null',
            '+++ b/link',
            '@@ -0,0 +1 @@',
            '+/etc/passwd',
            '\\ No newline at end of file',
            'diff --git a/logo.png b/logo.png',
            'deleted file mode 100644',
            'index 1..0',
            'GIT binary patch',
            'literal 0',
            'HcmV?d00001',
            '',
            'literal 3',
            'KcmZQzU|',
            '',
            '',
        ].join('\n'),
    );
    expect(files.map((file) => [file.path, file.kind, file.notes])).toEqual([
        ['run.sh', 'modified', ['Can now be run as a program']],
        ['link', 'added', ['A link to another file']],
        ['logo.png', 'deleted', ['Not text, so its lines can’t be shown']],
    ]);
    expect(files[1].hunks[0].lines[0].noNewline).toBe(true);
    expect(files.flatMap((file) => file.unread)).toEqual([]);
});

test('reads names Git quotes, names with spaces and empty files', () => {
    const files = readPatch(
        [
            'diff --git "a/caf\\303\\251 \\"x\\".txt" "b/caf\\303\\251 \\"x\\".txt"',
            'new file mode 100644',
            'index 0..0',
            'diff --git a/two b/words.txt b/two b/words.txt',
            'index 1..2 100644',
            '--- a/two b/words.txt\t',
            '+++ b/two b/words.txt\t',
            '@@ -1 +1 @@',
            '-a',
            '+b',
            '',
        ].join('\n'),
    );
    expect(files.map((file) => file.path)).toEqual(['café "x".txt', 'two b/words.txt']);
    expect(files[0].notes).toEqual(['Empty']);
});

test('keeps what it doesn’t understand, so that nothing goes unread', () => {
    const [file] = readPatch('diff --git a/a b/a\nsomething new from Git\n--- a/a\n+++ b/a\n@@ -1 +1 @@\n-a\n+b\n');
    expect(file.unread).toEqual(['something new from Git']);
    expect(readPatch('not a patch')).toEqual([expect.objectContaining({ unread: ['not a patch'] })]);
    // Cut short: the lines the header promised aren't there.
    expect(readPatch('diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1,3 +1,3 @@\n-a\n')[0].unread).toEqual([
        'The change ends early here.',
    ]);
});

test('marks the words that changed in a line', () => {
    const [before, after] = words('const RATE = 1200;', 'const RATE = 1300;');
    expect(before).toEqual([
        { text: 'const RATE = ', changed: false },
        { text: '1200', changed: true },
        { text: ';', changed: false },
    ]);
    expect(after.filter((part) => part.changed).map((part) => part.text)).toEqual(['1300']);
    // Two lines with little in common are better read whole.
    expect(words('return a + b;', 'throw new RangeError("no");')[0].some((part) => part.changed)).toBe(false);
});

test('pairs changed lines only', () => {
    const lines = marked(readPatch(modified)[0].hunks[0].lines);
    expect(lines[1].words?.some((part) => part.changed)).toBe(true);
    expect(lines[2].words?.some((part) => part.changed)).toBe(true);
    expect(lines[3].words).toBeUndefined();
});

test('shows characters that would hide or reorder text', () => {
    expect(seen(`a${String.fromCodePoint(0x202e)}b${String.fromCodePoint(0x200b)}c`)).toEqual([
        { text: 'a' },
        { hidden: 'U+202E' },
        { text: 'b' },
        { hidden: 'U+200B' },
        { text: 'c' },
    ]);
    expect(seen('col\tumn')).toEqual([{ text: 'col\tumn' }]);
    expect(seen('windows\r')).toEqual([{ text: 'windows' }, { hidden: 'U+000D' }]);
});

test('sorts files the way people read them', () => {
    expect(
        [
            'src/a.js',
            'test/a.js',
            'src/a.test.ts',
            'app/tests/x.py',
            'main_test.go',
            'CHANGELOG.md',
            'package-lock.json',
            'package.json',
        ].map(groupOf),
    ).toEqual(['code', 'tests', 'tests', 'tests', 'tests', 'docs', 'generated', 'code']);
});
