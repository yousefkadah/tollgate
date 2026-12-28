import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test } from 'vite-plus/test';

import type { Question } from './services';
import Which from './Which';

const asks = (question: Partial<Question>) =>
    renderToStaticMarkup(
        <Which question={{ organization_id: 1, provider: 'sentry', missing: null, choices: [], ...question }} />,
    ).replace(/<!-- -->/g, '');

test('someone in several organizations sees each by its name and its address', () => {
    const page = asks({
        choices: [
            { id: 'acme', name: 'Acme' },
            { id: 'acme-labs', name: 'Acme' },
        ],
    });
    expect(page).toContain('Which Sentry organization?');
    expect(page).toContain('You have 2.');
    // Two can have the same name, and anyone can choose one. The address tells them apart.
    expect(page.match(/>Acme</g)).toHaveLength(2);
    expect(page).toContain('>acme<');
    expect(page).toContain('>acme-labs<');
    expect(page).toContain('Cancel');
});

test('a site is named once, by its address', () => {
    const page = asks({
        provider: 'jira',
        choices: [
            { id: 'https://acme.atlassian.net', name: 'acme.atlassian.net' },
            { id: 'https://acme-sandbox.atlassian.net', name: 'acme-sandbox.atlassian.net' },
        ],
    });
    expect(page).toContain('Which Jira site?');
    expect(page.match(/>acme\.atlassian\.net</g)).toHaveLength(1);
});

test('the one that was meant is named when it is missing', () => {
    const page = asks({ missing: 'globex', choices: [{ id: 'acme', name: 'Acme' }] });
    expect(page).toMatch(/doesn’t reach <span[^>]*>globex</);
    expect(page).not.toContain('You have 1.');
});
