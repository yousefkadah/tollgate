import { describe, expect, it } from 'vite-plus/test';

import { onPage } from '../onPage';
import { readPatch } from '../changes/patch';
import { Details } from './Details';
import { Road } from './Road';
import { Shortened } from './Shortened';
import { Taught } from './Taught';
import { asRead } from './shorter';
import type { Files, Harness, Shortened as Made, Start } from './types';

const harness: Harness = {
    project: { id: 1, name: 'shop' },
    readable: true,
    may_start: true,
    ways: [
        { key: 'page', reads: 'handed' },
        { key: 'terminal', reads: 'claude' },
    ],
    usual: 'terminal',
    lessons: { on: true, kept: 1 },
    services: 0,
    kept_in: { writable: [], protected: ['tests/**'], sensitive: [], max_changed_files: 20, budget_cents: null },
    checked: { checks: ['tests'], reviewers: [], security: false },
    learned: { first: { passed: 0, of: 0 }, sent_back: 0, delivered: 0 },
};
const files: Files = {
    problem: null,
    list: [{ path: 'CLAUDE.md', kind: 'instructions', may_change: false }],
    more: 0,
    given: {
        claude: [
            {
                path: 'CLAUDE.md',
                through: null,
                characters: 90_000,
                over: true,
                shorter: { kept: 'CLAUDE-in-full.md', hindered: null },
            },
        ],
        codex: [],
        gemini: [],
        handed: [
            {
                path: 'CLAUDE.md',
                through: null,
                characters: 90_000,
                over: true,
                shorter: { kept: 'CLAUDE-in-full.md', hindered: null },
            },
        ],
    },
    limits: { claude: 40_000, codex: 32_768, handed: 40_000 },
};

/** The same with what `shorter` says of its one file. */
const having = (shorter: Start['shorter']): Files => {
    const [file] = files.given.claude!;
    return { ...files, given: { ...files.given, claude: [{ ...file, shorter }] } };
};

describe('what an agent gets on a project', () => {
    it('starts at what is to be fixed, with the run that fixes it', () => {
        const page = onPage(<Road harness={harness} files={files} />);
        expect(page).toMatch(/aria-pressed="true"[^>]*>.*?in a terminal/s);
        expect(page).toContain('Ready, with 1 thing to fix');
        expect(page).toContain('2.3 times as long as it should be');
        expect(page).toContain('href="/runs/create?project_id=1&amp;shorten=CLAUDE.md&amp;agent=claude-code-local"');
        expect(page).toContain('Let Claude shorten it');
        expect(page).toContain('90,000 characters');
        expect(page).toContain('Closed to agents');
    });

    it('offers no run that could not start, and says what helps', () => {
        const hindered = (path: string, why: 'link' | 'taken' | 'closed') =>
            onPage(<Road harness={harness} files={having({ kept: 'CLAUDE-in-full.md', hindered: { path, why } })} />);
        expect(hindered('CLAUDE.md', 'link')).toContain('only points to another file');
        expect(hindered('CLAUDE-in-full.md', 'taken')).toContain('already a file of that name');
        expect(hindered('CLAUDE.md', 'closed')).toContain('The rules close CLAUDE.md to agents');
        const viewer = onPage(<Road harness={{ ...harness, may_start: false }} files={files} />);
        for (const page of [
            hindered('CLAUDE.md', 'closed'),
            onPage(<Road harness={harness} files={having(null)} />),
            viewer,
        ])
            expect(page).not.toContain('/runs/create');
    });

    it('says that it is reading, and why it couldn’t', () => {
        expect(onPage(<Road harness={harness} files={undefined} />)).toContain('Reading the project’s files');
        const problem = { ...files, problem: 'fatal: repository not found' };
        const page = onPage(<Road harness={harness} files={problem} />);
        expect(page).toContain('couldn’t open the code of shop');
        expect(page).toContain('fatal: repository not found');
    });

    it('says that a file which is too long stays out where Tollgate hands it over', () => {
        const page = onPage(<Road harness={{ ...harness, usual: 'page' }} files={files} />);
        expect(page).toMatch(/aria-pressed="true"[^>]*>.*?with the button/s);
        expect(page).toContain('It reads your task. Your instructions stay out.');
        expect(page).toContain('CLAUDE.md is 2.3 times as long as it may be, so the agent starts without it');
        expect(page).not.toContain('Tollgate gives it the instructions');
    });

    it('starts at the checks when there are none, and at the first stop when all is well', () => {
        const none = { ...harness, checked: { ...harness.checked, checks: [] } };
        const short = { ...files, given: {} };
        expect(onPage(<Road harness={none} files={short} />)).toContain('Nothing tries its change out');
        const page = onPage(<Road harness={harness} files={short} />);
        expect(page).toMatch(/aria-current="step"[^>]*>.*?What does it read\?/s);
        expect(page).not.toContain('Needs a look');
    });

    it('shows what keeps an agent in', () => {
        const page = onPage(
            <Details stop="closed" harness={harness} files={files} way={{ key: 'page', reads: 'handed' }} />,
        );
        expect(page).toContain('tests/**');
        expect(page).toContain('At most 20 changed files');
        expect(page).toContain('your own Claude plan');
    });
});

describe('a file that was shortened', () => {
    const made: Made = {
        path: 'CLAUDE.md',
        kept: 'CLAUDE-in-full.md',
        kept_whole: true,
        before: 90_000,
        after: 9_000,
        over: false,
    };
    const patch = readPatch(
        `diff --git a/CLAUDE-in-full.md b/CLAUDE-in-full.md
new file mode 100644
--- /dev/null
+++ b/CLAUDE-in-full.md
@@ -0,0 +1,2 @@
+# Shop
+Long.
diff --git a/CLAUDE.md b/CLAUDE.md
--- a/CLAUDE.md
+++ b/CLAUDE.md
@@ -1,2 +1,2 @@
 # Shop
-Long.
+Short.
`,
    );

    it('shows the new text alone, and the moved one last', () => {
        const [short, moved] = asRead(patch, made);
        expect([short.path, moved.path]).toEqual(['CLAUDE.md', 'CLAUDE-in-full.md']);
        expect(short.hunks[0].lines.map(({ op, text }) => `${op}${text}`)).toEqual([' # Shop', '+Short.']);
        expect(short.notes[0]).toContain('The old one is in CLAUDE-in-full.md, word for word');
        expect(short.removed).toBe(1);
    });

    it('hides nothing of a change that lost some of the old text', () => {
        expect(asRead(patch, { ...made, kept_whole: false })).toBe(patch);
        expect(asRead(patch, null)).toBe(patch);
    });

    it('says what became of it', () => {
        const page = onPage(<Shortened made={made} read={() => undefined} />);
        expect(page).toContain('CLAUDE.md is short now');
        expect(page).toContain('90,000 characters');
        expect(page).toContain('Nothing is lost');
        expect(page).toContain('Read the new CLAUDE.md');
        expect(onPage(<Shortened made={{ ...made, over: true }} read={null} />)).toContain('is still too long');
        expect(onPage(<Shortened made={{ ...made, kept_whole: false }} read={null} />)).toContain(
            'Look at what is missing before you approve',
        );
    });
});

describe('the sign beside the approval', () => {
    it('is there only for a change that tells later agents something', () => {
        const open = () => null;
        expect(onPage(<Taught files={[]} open={open} />)).toBe('');
        const page = onPage(<Taught files={[{ path: 'CLAUDE.md', kind: 'instructions' }]} open={open} />);
        expect(page).toContain('This change touches 1 file that later agents work by');
        expect(page).toContain('CLAUDE.md');
    });
});
