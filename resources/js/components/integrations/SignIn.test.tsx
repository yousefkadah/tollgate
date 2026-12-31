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

test('a sign-in that goes through a server of Tollgate’s says so', () => {
    const relayed = panel({ provider: 'bitbucket', onePress: 'relayed' });
    expect(relayed).toContain('Continue on Bitbucket<');
    expect(relayed).toContain('Tollgate’s sign-in server');
    expect(relayed).toContain('Your code never goes there.');
    expect(panel({ provider: 'bitbucket', onePress: 'back' })).not.toContain('sign-in server');
    expect(panel({})).not.toContain('sign-in server');
});

test('an app on a server of one’s own is told the page that only this server sends people back to', () => {
    const shown = (asking: Partial<ComponentProps<typeof SignIn>>) =>
        /Address to come back to<\/span><span[^>]*>([^<]*)</.exec(panel({ provider: 'gitlab', ...asking }))?.[1];
    const shared = 'http://localhost:8000/integrations/callback';
    expect(shown({ settings: { url: 'https://gitlab.example.com:8443/' } })).toBe(
        `${shared}/gitlab.example.com_3a8443`,
    );
    // Whoever made one there before has to add the address to that one, and makes no other.
    const before = panel({ provider: 'gitlab', settings: { url: 'https://gitlab.example.com', client_id: 'theirs' } });
    expect(before).toContain('Open the app you made there');
    expect(before).not.toContain('Press Add new application');
    const typing = panel({ provider: 'gitlab', settings: { url: 'gitlab.example' } });
    expect(typing).toContain('Type your server’s address below');
    expect(typing).not.toContain(shared);
    // An app that someone made at gitlab.com themselves.
    expect(shown({ onePress: undefined })).toBe(shared);
    expect(shown({})).toBeUndefined();
});

test('a connection that stopped says where it goes on, and one that works promises nothing', () => {
    expect(panel({ settings: { url: site, problem } })).toContain('>acme.atlassian.net<');
    expect(panel({ settings: { url: site } })).not.toContain('acme.atlassian.net');
});

test('a system of their own is told apart by its address, and says what it needs', () => {
    const own = panel({ provider: 'own_system' });
    expect(own).toMatch(/Where is it\?.*name="url".*Allow Tollgate on your system, and come back/);
    expect(own).toContain('Your system asks you to log in and say yes.');
    expect(own).toContain('Tollgate shows your team the tasks you may see there');
    expect(own).toContain('Continue on your system');
    // Whoever runs it may have to allow this Tollgate first.
    expect(own).toMatch(
        /What your system needs.*OpenAPI.*MCP.*oauth\/register.*Your Tollgate<\/span><span[^>]*>http:\/\/localhost:8000</,
    );
    expect(panel({})).not.toContain('What your system needs');
});
