import { describe, expect, it } from 'vite-plus/test';

import { onPage } from '../onPage';
import { Details } from './Details';
import { Road } from './Road';
import { Taught } from './Taught';
import type { Files, Harness } from './types';

const harness: Harness = {
    project: { id: 1, name: 'shop' },
    readable: true,
    ways: [
        { key: 'page', reads: 'handed' },
        { key: 'terminal', reads: 'claude' },
    ],
    usual: 'terminal',
    lessons: { on: true, kept: 1 },
    services: 0,
    kept_in: { writable: [], protected: ['tests/**'], max_changed_files: 20, budget_cents: null },
    checked: { checks: ['tests'], reviewers: [], security: false },
    learned: { first: { passed: 0, of: 0 }, sent_back: 0, delivered: 0 },
};
const files: Files = {
    problem: null,
    list: [{ path: 'CLAUDE.md', kind: 'instructions', may_change: false }],
    more: 0,
    given: {
        claude: [{ path: 'CLAUDE.md', through: null, characters: 90_000, over: true }],
        codex: [],
        gemini: [],
        handed: [{ path: 'CLAUDE.md', through: null, characters: 90_000, over: true }],
    },
    limits: { claude: 40_000, codex: 32_768, handed: 40_000 },
};

describe('the road of a project', () => {
    it('starts with how its latest run was started, and marks what is too long', () => {
        const page = onPage(<Road harness={harness} files={files} />);
        expect(page).toMatch(/aria-pressed="true"[^>]*>.*?in your terminal/s);
        expect(page).toContain('needs a look');
        expect(page).toContain('2.3 times the length');
        expect(page).toContain('90,000 characters');
        expect(page).toContain('Closed to agents');
    });

    it('says that it is reading, and why it couldn’t', () => {
        expect(onPage(<Road harness={harness} files={undefined} />)).toContain('Reading the project’s files');
        const problem = { ...files, problem: 'Tollgate can’t read /gone' };
        expect(onPage(<Road harness={harness} files={problem} />)).toContain('Tollgate can’t read /gone');
    });

    it('says that a file which is too long stays out where Tollgate hands it over', () => {
        const page = onPage(<Road harness={{ ...harness, usual: 'page' }} files={files} />);
        expect(page).toMatch(/aria-pressed="true"[^>]*>.*?with the button/s);
        expect(page).toContain('needs a look');
        expect(page).toContain('CLAUDE.md is 2.3 times as long as a file may be here, so it stays out.');
        expect(page).toContain('nothing in there starts by itself');
        expect(page).not.toContain('Tollgate gives it the instructions');
    });

    it('shows what keeps an agent in', () => {
        const page = onPage(
            <Details station="kept" harness={harness} files={files} way={{ key: 'page', reads: 'handed' }} />,
        );
        expect(page).toContain('tests/**');
        expect(page).toContain('At most 20 changed files');
        expect(page).toContain('your own Claude plan');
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
