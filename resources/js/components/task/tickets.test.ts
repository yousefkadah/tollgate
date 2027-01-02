import { expect, test } from 'vite-plus/test';

import type { Project } from '../../types';
import { type OpenTicket, type Tracker, isOver, listOf, listsOf, matching, together, typed } from './tickets';

const ticket = (id: string, more: Partial<OpenTicket> = {}): OpenTicket => ({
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
const tracker = (provider: Tracker['provider'], lists: string[] = []): Tracker => ({
    provider,
    name: provider,
    connected: true,
    lists,
    one_press: null,
});
const project = (id: number, code_host: Project['code_host']) =>
    ({ id, name: `p${id}`, code_host, repo: `acme/p${id}` }) as Project;
const own = tracker('own_system', ['tasks', 'desk-tasks']);

test('a search looks at everything a row shows', () => {
    const tickets = [ticket('41'), ticket('43', { title: 'The list jumps', assignee: 'Grace', status: 'in progress' })];
    const found = (query: string) => matching(tickets, query).map(({ reference }) => reference.split('#')[1]);
    expect(found('')).toEqual(['41', '43']);
    expect(found('midnight ADA')).toEqual(['41']);
    expect(found('in progress')).toEqual(['43']);
    expect(found('#43')).toEqual(['43']);
    expect(found('midnight grace')).toEqual([]);
});

test('a number that isn’t listed can still be loaded', () => {
    const tickets = [ticket('41')];
    const other = (query: string) => typed(query, own, 'desk-tickets#', tickets);
    for (const query of ['7', ' #7 ', 'desk-tickets#7']) expect(other(query)).toBe('desk-tickets#7');
    expect(other('ENG-7')).toBe('desk-tickets#ENG-7');
    // It is there to press, or it is no number.
    for (const query of ['41', '', 'midnight', '7 days', 'desk-tasks#7']) expect(other(query)).toBeNull();
});

test('each tracker has numbers of its own kind', () => {
    const jira = tracker('jira');
    expect(typed('eng-7', jira, '', [])).toBe('ENG-7');
    for (const query of ['7', 'fees', 'ENG-']) expect(typed(query, jira, '', [])).toBeNull();
    const github = tracker('github');
    expect(typed('#7', github, 'acme/shop#', [])).toBe('acme/shop#7');
    expect(typed('acme/app#7', github, 'acme/shop#', [])).toBe('acme/app#7');
    expect(typed('fees', github, 'acme/shop#', [])).toBeNull();
    // Where none of the projects is there, a number alone says too little.
    expect(typed('7', github, '', [])).toBeNull();
    expect(typed('group/sub/app#7', tracker('gitlab'), '', [])).toBe('group/sub/app#7');
});

test('a code host has a list for each project on it, and others one for all', () => {
    const projects = [project(1, 'github'), project(2, 'gitlab'), project(3, 'github')];
    const lists = (of: Tracker) => listsOf(of, projects).map(({ name, project, before }) => [name, project, before]);
    expect(lists(tracker('github'))).toEqual([
        ['p1', 1, 'acme/p1#'],
        ['p3', 3, 'acme/p3#'],
    ]);
    expect(lists(tracker('jira'))).toEqual([['jira', 1, '']]);
    expect(lists(own)).toEqual([
        ['Tasks', 1, 'tasks#'],
        ['Desk tasks', 1, 'desk-tasks#'],
    ]);
    expect(listsOf(tracker('github'), [project(2, 'gitlab')])).toEqual([]);
    expect(listsOf(own, [])).toEqual([]);
});

test('a list is found by the ticket that is loaded from it', () => {
    const lists = listsOf(own, [project(1, 'github')]);
    expect(listOf('desk-tasks#7', lists)?.list).toBe('desk-tasks');
    expect(listOf('ENG-7', lists)).toBeUndefined();
    expect(listOf(null, lists)).toBeUndefined();
});

test('a ticket is late from the day after it was due', () => {
    const today = new Date(2026, 11, 31, 23, 59);
    expect(isOver('2026-12-30', today)).toBe(true);
    expect(isOver('2026-12-31', today)).toBe(false);
    for (const unclear of [null, 'yesterday', '30/12/2026']) expect(isOver(unclear, today)).toBe(false);
});

test('names are read as people write them', () => {
    expect(together(['Jira'])).toBe('Jira');
    expect(together(['GitLab', 'Jira', 'Linear'])).toBe('GitLab, Jira and Linear');
});
