import { beforeEach, describe, expect, it, vi } from 'vite-plus/test';

import type { AgentRun } from '../../types';
import { onPage } from '../onPage';
import { Report } from './Report';
import { type Marks, none } from './marks';
import { LONGEST_TASK, taskOf } from './task';
import type { Analysis, Picked } from './types';

const marked = vi.hoisted(() => ({ marks: null as Marks | null }));
vi.mock('./marks', async (original) => ({
    ...(await original<typeof import('./marks')>()),
    useMarks: () => marked.marks ?? { ticked: [], notes: {}, more: '' },
}));
beforeEach(() => {
    marked.marks = null;
});

const picked = (said: Partial<Picked> = {}): Picked => ({
    run: 1,
    commit: '2bcc2d7344800000',
    points: [
        { number: 2, title: 'The form forgets the language', text: '**2. The form**\n\nIt forgets.' },
        { number: 5, title: 'A word is missing', text: '**5. A word**' },
    ],
    text: null,
    hidden: [],
    ...said,
});

describe('the task from a report', () => {
    it('holds the points word for word, each with the person’s note', () => {
        const task = taskOf(picked(), { ticked: [2, 5], notes: { 5: ' Ask Dana. ' }, more: 'Keep it small' });
        expect(task.split('\n')[0]).toBe('Fix: The form forgets the language; A word is missing');
        expect(task).toContain('run 1, at commit 2bcc2d734480');
        expect(task).toContain('**2. The form**\n\nIt forgets.\n\n---\n\n**5. A word**\n\nMy note on this: Ask Dana.');
        expect(task.indexOf('Keep it small')).toBeLessThan(task.indexOf('**2. The form**'));
        expect(task).toContain('If one isn’t true, leave the code as it is');
    });

    it('says nothing of notes where there are none', () => {
        const task = taskOf(picked({ points: picked().points.slice(0, 1), commit: null }), none);
        expect(task).not.toContain('My note');
        expect(task).not.toContain('What I add');
        expect(task).toContain('found this (run 1). Look it up');
    });

    it('keeps its first line short, and takes a report without points as a whole', () => {
        const many = Array.from({ length: 12 }, (_, index) => ({
            number: index + 1,
            title: `Something that is wrong on page ${index + 1}`,
            text: 'x',
        }));
        const first = taskOf(picked({ points: many }), none).split('\n')[0];
        expect(first.length).toBeLessThan(130);
        expect(first).toMatch(/; and 9 more$/);
        const whole = taskOf(picked({ points: [], text: 'All of it.' }), none);
        expect(whole.startsWith('Do what the report of run 1 suggests\n')).toBe(true);
        expect(whole.endsWith('---\n\nAll of it.')).toBe(true);
    });
});

const run = { id: 1, project_id: 2, base_commit: null, status: 'completed', mode: 'analyze' } as AgentRun;
const analysis = (said: Partial<Analysis> = {}): Analysis => ({
    passages: [
        { text: '## Most serious', point: null },
        { text: '**1. The form**', point: { number: 1, title: 'The form' } },
        { text: '**2. The menu**', point: { number: 2, title: 'The menu' } },
    ],
    fixes: [],
    left_alone: [],
    may_start: true,
    ...said,
});
const shown = (said: Partial<Analysis> = {}) => onPage(<Report run={run} analysis={analysis(said)} />);
const text = (html: string) => html.replace(/<[^>]*>/g, ' ').replace(/\s+/g, ' ');

describe('a report on its run’s page', () => {
    it('starts a run for what was ticked', () => {
        expect(shown()).not.toContain('/runs/create');
        expect(text(shown())).toContain('2 points . Tick what the next run fixes.');

        marked.marks = { ticked: [2], notes: { 2: 'Ask Dana' }, more: '' };
        const html = shown();
        expect(html).toContain('href="/runs/create?project_id=2&amp;report=1&amp;points=2"');
        expect(text(html)).toContain('Fix this point');
        expect(html).toContain('Ask Dana');
        expect(html.match(/<input type="checkbox"[^>]*checked=""/g)).toHaveLength(1);
        expect(html).not.toContain('Dana&'); // Notes are nobody else's, so they stay out of the address.
    });

    it('shows which points have a run, and how that stands', () => {
        const fixes = [
            { id: 7, status: 'awaiting_approval' as const, points: [1] },
            { id: 8, status: 'declined' as const, points: [2] },
        ];
        const html = shown({ fixes });
        expect(text(html)).toContain('Run 7 waits for a person');
        expect(text(html)).toContain('Run 8 was stopped');
        expect(html).toContain('aria-label="The form, run 7 waits for a person"');
        expect(text(html)).toContain('Tick all that have no run');
    });

    it('is only read by whoever may start no runs', () => {
        const html = shown({ may_start: false });
        expect(html).not.toContain('checkbox');
        expect(html).not.toContain('/runs/create');
        expect(text(html)).toContain('The menu');
    });

    it('starts from the whole of a report without points, unless that is too long', () => {
        const words = (long: string) => shown({ passages: [{ text: long, point: null }] });
        expect(words('All is well.')).toContain('href="/runs/create?project_id=2&amp;report=1"');
        const html = words('x'.repeat(LONGEST_TASK));
        expect(html).not.toContain('/runs/create');
        expect(text(html)).toContain('longer than what a run can be told');
    });
});
