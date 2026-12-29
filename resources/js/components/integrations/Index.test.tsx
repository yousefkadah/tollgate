import { expect, test } from 'vite-plus/test';

import Index from '../../pages/Integrations/Index';
import type { Organization } from '../../types';
import { onPage } from '../onPage';

test('another page can send someone here for one of their organizations', () => {
    const organizations = [
        { id: 1, name: 'Acme' },
        { id: 2, name: 'Umbrella' },
    ] as Organization[];
    const chosen = (query: string) => {
        const html = onPage(
            <Index
                organizations={organizations}
                integrations={[]}
                github_setups={[]}
                question={null}
                adds_projects={[]}
                without_account={[]}
                one_press={{}}
                comes_back_to={{}}
            />,
            { url: `/integrations${query}`, auth: { user: null }, helper: null, guide: null },
        );
        return /<option value="(\d+)" selected="">/.exec(html)?.[1];
    };
    expect(chosen('?organization=2#sentry')).toBe('2');
    expect(chosen('')).toBe('1');
    // One they aren't in.
    expect(chosen('?organization=3')).toBe('1');
});
