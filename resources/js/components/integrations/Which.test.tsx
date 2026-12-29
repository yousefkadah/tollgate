import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test } from 'vite-plus/test';

import type { Question } from './services';
import Which from './Which';

const asks = (question: Partial<Question>) =>
    renderToStaticMarkup(
        <Which
            question={{
                organization_id: 1,
                provider: 'sentry',
                missing: null,
                in_use: [],
                choices: [
                    { id: 'acme', name: 'Acme' },
                    { id: 'acme-labs', name: 'Acme' },
                ],
                ...question,
            }}
        />,
    ).replace(/<!-- -->/g, '');

const sites = [
    { id: 'https://acme.atlassian.net', name: 'acme.atlassian.net' },
    { id: 'https://acme-sandbox.atlassian.net', name: 'acme-sandbox.atlassian.net' },
];

/** The choice that a button with these words sends. */
const sends = (page: string, words: string) =>
    [...page.matchAll(/<button [^>]*name="choice"[^>]*>.*?<\/button>/g)]
        .filter(([button]) => button.includes(words))
        .map(([button]) => /value="([^"]*)"/.exec(button)?.[1]);

test('someone in several organizations sees each by its name and its address', () => {
    const page = asks({});
    expect(page).toContain('Which Sentry organization?');
    expect(page).toContain('You have 2.');
    // Two can have the same name, and anyone can choose one. The address tells them apart.
    expect(page.match(/>Acme</g)).toHaveLength(2);
    expect(page).toContain('>acme<');
    expect(page).toContain('>acme-labs<');
    expect(page).not.toContain('In use now');
});

test('a press sends the address, and cancelling closes the question', () => {
    const page = asks({ provider: 'jira', choices: sites });
    const [choices, cancel] = page.split('</ul>');
    expect(choices).toContain('action="/integrations/sign-in/choice" method="post"');
    expect(sends(page, 'acme-sandbox.atlassian.net')).toEqual(['https://acme-sandbox.atlassian.net']);
    expect(sends(asks({}), '>acme-labs<')).toEqual(['acme-labs']);
    expect(cancel).toMatch(/action="\/integrations\/sign-in\/choice" method="delete"><button [^>]*>Cancel</);
    expect(sends(cancel, 'Cancel')).toEqual([]);
});

test('a site is named once, by its address', () => {
    const page = asks({ provider: 'jira', choices: sites });
    expect(page).toContain('Which Jira site?');
    expect(page.match(/>acme\.atlassian\.net</g)).toHaveLength(1);
});

test('the one that was meant is named when it is missing, with the way to it', () => {
    const page = asks({ missing: 'globex', choices: [{ id: 'acme', name: 'Acme' }] });
    expect(page).toMatch(/doesn’t reach <span[^>]*>globex</);
    expect(page).toContain('switch to your account for it on Sentry’s page');
    expect(page).not.toContain('You have 1.');
    const jira = asks({ provider: 'jira', missing: 'initech.atlassian.net', choices: sites });
    expect(jira).toContain('choose it on Atlassian’s page');
});

test('the one that is connected says so', () => {
    const page = asks({ in_use: ['acme-labs'] });
    expect(page.match(/In use now/g)).toHaveLength(1);
    expect(sends(page, 'Keep')).toEqual(['acme-labs']);
    expect(sends(page, '>Connect<')).toEqual(['acme']);
    expect(page).toContain('Tollgate uses only the one you press.');
});

test('a code host can have several connected, and one more takes nothing from them', () => {
    const choices = ['acme', 'globex', 'initech'].map((name) => ({ id: name, name }));
    const page = asks({ provider: 'bitbucket', choices, in_use: ['acme', 'globex'] });
    expect(page).toContain('Which Bitbucket Cloud workspace?');
    expect(page).toContain('What is connected already stays connected.');
    expect(sends(page, 'Keep')).toEqual(['acme', 'globex']);
    expect(sends(page, '>Connect<')).toEqual(['initech']);
    expect(asks({ provider: 'bitbucket', choices })).toContain('Tollgate uses only the one you press.');
});
