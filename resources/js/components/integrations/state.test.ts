import { expect, test } from 'vite-plus/test';

import type { IntegrationRow } from './services';
import { inOrder, losses, problemOf, reached, stateOf } from './state';

const row = (provider: string, settings: IntegrationRow['settings'] = {}, has_token = true): IntegrationRow => ({
    id: 1,
    organization_id: 1,
    provider,
    account: settings.account ?? null,
    settings,
    has_token,
    uses: { projects: [], rules: null },
});

test('a connection that stopped never looks connected', () => {
    expect(stateOf(undefined)).toBe('off');
    expect(stateOf(row('gitlab'))).toBe('on');
    expect(stateOf(row('gitlab', { problem: 'It expired.' }))).toBe('stopped');
    expect(stateOf(row('gitlab', {}, false))).toBe('stopped');
    expect(problemOf(row('gitlab', {}, false))).toBe('Its token is missing.');
});

test('those that stopped come first', () => {
    const rows = [row('sentry'), row('github'), row('jira', { problem: 'It expired.' })];
    expect(inOrder(rows, ['github', 'jira', 'sentry']).map(({ provider }) => provider)).toEqual([
        'jira',
        'github',
        'sentry',
    ]);
});

test('says whose it is and what it reaches', () => {
    expect(reached(row('github', { account: 'dev', repositories: 'all', reaches: '91 repositories' }))).toBe(
        'dev · 91 repositories',
    );
    // Its name is in the card's title where there are several.
    expect(reached(row('github', { account: 'dev', reaches: '91 repositories' }), true)).toBe('91 repositories');
    expect(reached(row('github', { account: 'dev', repositories: 'selected' }))).toBe(
        'dev · the repositories you chose',
    );
    expect(reached(row('gitlab', { who: 'dev', url: 'https://git.example.com' }))).toBe(
        'dev · https://git.example.com',
    );
    // Where it describes itself says nothing to a person.
    expect(reached(row('own_system', { reaches: 'tasks', url: 'https://crm.example.com/openapi.json' }))).toBe(
        'tasks · crm.example.com',
    );
    expect(reached(row('datadog'))).toBe('With a token');
});

test('names each thing that stops, with the projects it stops in', () => {
    const uses: IntegrationRow['uses'] = {
        projects: [
            { id: 1, name: 'web', for: ['code', 'tickets'] },
            { id: 2, name: 'api', for: ['code'] },
        ],
        rules: 'acme/policy',
    };
    expect(losses('GitHub', uses)).toEqual([
        { ids: [1, 2], says: 'No run starts from the code on GitHub, and no approved change is delivered there.' },
        { ids: [1], says: 'Marked tickets on GitHub start no runs.' },
        { ids: [], says: 'Rules are no longer read from acme/policy. Those in force stay in force.' },
    ]);
    expect(losses('GitHub', { projects: [], rules: null })).toEqual([]);

    // A tracker is there for people to give tickets to runs, so that stops in any case.
    const given: IntegrationRow['uses'] = { projects: [{ id: 3, name: 'shop', for: ['given'] }], rules: null };
    expect(losses('Jira', given, true)).toEqual([
        {
            ids: [3],
            says: 'No run can be given a ticket from Jira, and Tollgate writes nothing under the ones it was given.',
        },
    ]);
    expect(losses('Jira', { projects: [], rules: null }, true)).toEqual([
        { ids: [], says: 'No run can be given a ticket from Jira. None was in the last 90 days.' },
    ]);
    // Tollgate only reads there, so it can't stop writing.
    expect(losses('crm.example.com', given, true, true)).toEqual([
        { ids: [3], says: 'No run can be given a ticket from crm.example.com.' },
    ]);
});
