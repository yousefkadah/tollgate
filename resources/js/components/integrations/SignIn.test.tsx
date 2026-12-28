import type { ComponentProps } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test } from 'vite-plus/test';

import SignIn from './SignIn';

const panel = (asking: Partial<ComponentProps<typeof SignIn>>) =>
    renderToStaticMarkup(
        <SignIn
            provider="jira"
            organization={1}
            renews={undefined}
            settings={{}}
            onePress="back"
            comesBackTo="http://localhost:8000/integrations/callback"
            drafted={false}
            byToken={() => {}}
            {...asking}
        />,
    ).replace(/<!-- -->/g, '');

const site = 'https://acme.atlassian.net';
const problem = 'Jira ended Tollgate’s sign-in.';

test('what the setup helper filled in is there to check', () => {
    const jira = panel({ drafted: true, settings: { url: site } });
    expect(jira).toMatch(/Jira site<\/span><span[^>]*>acme\.atlassian\.net</);
    expect(jira).toContain('Check it, then press Continue on Atlassian.');
    const sentry = panel({ provider: 'sentry', drafted: true, settings: { organization: 'acme' } });
    expect(sentry).toMatch(/Sentry organization<\/span><span[^>]*>acme</);
    // It asks for a check only where there is something to check.
    const nothing = panel({ provider: 'sentry', drafted: true });
    expect(nothing).toContain('Press Continue on Sentry.');
    expect(nothing).not.toContain('Check it');
});

test('a connection that stopped says where it goes on, and one that works promises nothing', () => {
    expect(panel({ settings: { url: site, problem } })).toContain('>acme.atlassian.net<');
    expect(panel({ settings: { url: site } })).not.toContain('acme.atlassian.net');
});
