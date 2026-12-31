import { expect, test } from 'vite-plus/test';

import Index from '../../pages/Integrations/Index';
import type { Organization } from '../../types';
import { onPage } from '../onPage';
import type { OnePress } from './services';

const organizations = [
    { id: 1, name: 'Acme' },
    { id: 2, name: 'Umbrella' },
] as Organization[];
const page = (query: string, onePress: Record<string, OnePress> = {}) =>
    onPage(
        <Index
            organizations={organizations}
            integrations={[]}
            github_setups={[]}
            question={null}
            adds_projects={[]}
            without_account={[]}
            sign_ins={[]}
            one_press={{ sentry: 'back', ...onePress }}
            comes_back_to={{}}
        />,
        { url: `/integrations${query}`, auth: { user: null }, helper: null, guide: null },
    );

test('another page can send someone here for one of their organizations', () => {
    const chosen = (query: string) => /<option value="(\d+)" selected="">/.exec(page(query))?.[1];
    expect(chosen('?organization=2&connect=sentry')).toBe('2');
    expect(chosen('')).toBe('1');
    // One they aren't in.
    expect(chosen('?organization=3')).toBe('1');
});

test('the service someone came for is the one that stands out', () => {
    const strong = (query: string) =>
        [...page(query).matchAll(/<button[^>]*class="[^"]*\bbg-sign text-white[^"]*"[^>]*>(.*?)<\/button>/g)].map(
            ([, inside]) => inside.replace(/<[^>]*>/g, ''),
        );
    expect(strong('?connect=sentry')).toEqual(['Connect Sentry']);
    expect(strong('')).toEqual([]);
});

test('who is about to be sent to Atlassian reads what to do if its page lists nothing', () => {
    const hint = 'lists no site, your account there has no Jira';
    expect(page('', { jira: 'back' })).toContain(hint);
    // Where a form comes first, there is no such page.
    expect(page('')).not.toContain(hint);
});
