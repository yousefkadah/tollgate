import { expect, test } from 'vite-plus/test';

import { type OpenTask, isOver, listName, listOf, matching, typed } from './tasks';

const task = (id: string, more: Partial<OpenTask> = {}): OpenTask => ({
    reference: `desk-tickets#${id}`,
    title: 'Fees are doubled at midnight',
    status: 'new',
    priority: 'high',
    assignee: 'Ada Lovelace',
    taken: true,
    project: null,
    due: null,
    run: null,
    ...more,
});

test('a search looks at everything a row shows', () => {
    const tasks = [task('41'), task('43', { title: 'The list jumps', assignee: 'Grace', status: 'in progress' })];
    const found = (query: string) => matching(tasks, query).map(({ reference }) => reference.split('#')[1]);
    expect(found('')).toEqual(['41', '43']);
    expect(found('midnight ADA')).toEqual(['41']);
    expect(found('in progress')).toEqual(['43']);
    expect(found('#43')).toEqual(['43']);
    expect(found('midnight grace')).toEqual([]);
});

test('a number that isn’t listed can still be loaded', () => {
    const tasks = [task('41')];
    for (const query of ['7', ' #7 ', 'desk-tickets#7']) {
        expect(typed(query, 'desk-tickets', tasks)).toBe('desk-tickets#7');
    }
    expect(typed('ENG-7', 'desk-tickets', tasks)).toBe('desk-tickets#ENG-7');
    // It is there to press, or it is no number.
    for (const query of ['41', '', 'midnight', '7 days', 'desk-tasks#7']) {
        expect(typed(query, 'desk-tickets', tasks)).toBeNull();
    }
});

test('a list is found by the task that is loaded from it', () => {
    const lists = ['tasks', 'desk-tasks'];
    expect(listOf('desk-tasks#7', lists)).toBe('desk-tasks');
    expect(listOf('ENG-7', lists)).toBeUndefined();
    expect(listOf(null, lists)).toBeUndefined();
    expect(listName('desk-tasks')).toBe('Desk tasks');
});

test('a task is late from the day after it was due', () => {
    const today = new Date(2026, 11, 31, 23, 59);
    expect(isOver('2026-12-30', today)).toBe(true);
    expect(isOver('2026-12-31', today)).toBe(false);
    for (const unclear of [null, 'yesterday', '30/12/2026']) expect(isOver(unclear, today)).toBe(false);
});
