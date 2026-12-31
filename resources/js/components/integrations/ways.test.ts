import { expect, test } from 'vite-plus/test';

import type { IntegrationRow } from './services';
import { calledBy, canSignIn, goesStraight, pageOf } from './ways';

const row = (provider: string, settings: IntegrationRow['settings']): IntegrationRow => ({
    id: 1,
    organization_id: 1,
    provider,
    account: null,
    settings,
    has_token: true,
    uses: { projects: [], rules: null },
});

test('one press goes straight there, unless something has to be chosen or set up first', () => {
    expect(goesStraight('jira', 'back')).toBe(true);
    expect(goesStraight('sentry', 'back')).toBe(true);
    expect(goesStraight('pagerduty', 'back')).toBe(true);
    expect(goesStraight('gitlab', 'back')).toBe(true);
    // Tollgate has no app there yet.
    expect(goesStraight('pagerduty', undefined)).toBe(false);
    // Which site, and which organization.
    expect(goesStraight('datadog', 'back')).toBe(false);
    expect(goesStraight('azure_devops', 'back')).toBe(false);
    // A code to compare, on a server that Sentry can't send people back to.
    expect(goesStraight('sentry', 'code')).toBe(false);
    // By way of Tollgate's sign-in server, or of an app of whoever runs this one.
    expect(goesStraight('bitbucket', 'relayed')).toBe(true);
    expect(goesStraight('bitbucket', 'back')).toBe(true);
    expect(goesStraight('bitbucket', undefined)).toBe(false);
});

test('connecting again goes straight to where the account was', () => {
    const signed_in = true;
    const datadog = row('datadog', { url: 'https://app.datadoghq.eu', signed_in });
    expect(goesStraight('datadog', 'back', datadog)).toBe(true);
    expect(goesStraight('jira', 'back', row('jira', { url: 'https://acme.atlassian.net', signed_in }))).toBe(true);
    const devops = row('azure_devops', { url: 'https://dev.azure.com/contoso', signed_in });
    expect(goesStraight('azure_devops', 'back', devops)).toBe(true);
    expect(goesStraight('sentry', 'back', row('sentry', { url: null, organization: 'acme', signed_in }))).toBe(true);
    // A server of their own knows only the app they made there.
    expect(goesStraight('gitlab', 'back', row('gitlab', { url: 'https://git.example.com', signed_in }))).toBe(false);
    const own = row('sentry', { url: 'https://sentry.example.com', organization: 'acme', signed_in });
    expect(goesStraight('sentry', 'back', own)).toBe(false);
});

test('a connection by token becomes a sign-in only where people can sign in', () => {
    const cloud = { url: 'https://acme.atlassian.net', email: 'dev@example.com' };
    expect(canSignIn('jira', 'back', cloud)).toBe(true);
    expect(goesStraight('jira', 'back', row('jira', cloud))).toBe(true);
    // What the setup helper filled in, before anyone connected it.
    expect(canSignIn('jira', 'back', { url: 'https://acme.atlassian.net/' })).toBe(true);
    expect(canSignIn('jira', 'back', { url: 'https://acme.atlassian.net/jira/projects?page=2' })).toBe(true);
    const own = { url: 'https://jira.example.com' };
    expect(canSignIn('jira', 'back', own)).toBe(false);
    expect(canSignIn('jira', 'back', { url: 'https://jira.example.com/acme.atlassian.net' })).toBe(false);
    expect(goesStraight('jira', 'back', row('jira', own))).toBe(false);
    // A government's site takes only keys.
    expect(canSignIn('datadog', 'back', { url: 'https://app.ddog-gov.com' })).toBe(false);
    expect(canSignIn('datadog', 'back', { url: 'https://us5.datadoghq.com' })).toBe(true);
    expect(canSignIn('datadog', 'back')).toBe(true);
    // An app they make themselves would be no use there without its secret.
    expect(canSignIn('bitbucket', undefined)).toBe(false);
    expect(canSignIn('bitbucket', undefined, { organization: 'acme' })).toBe(false);
    expect(canSignIn('bitbucket', 'relayed', { organization: 'acme' })).toBe(true);
    expect(canSignIn('gitlab', undefined)).toBe(true);
    expect(canSignIn('github', undefined)).toBe(false);
});

// The same cases as in the core's tests: what the panel shows is compared with what comes back.
test('each server sends people back to a page of its own', () => {
    for (const [address, page] of [
        ['https://gitlab.example.com', 'gitlab.example.com'],
        [' https://gitlab.example.com/ ', 'gitlab.example.com'],
        ['https://gitlab.example.com/code?a=b', 'gitlab.example.com'],
        ['https://GitLab.Example.com', 'gitlab.example.com'],
        ['https://gitlab.example.com:8443', 'gitlab.example.com_3a8443'],
        ['https://gitlab.example.com#a', 'gitlab.example.com'],
        ['https://a_1', 'a_5f1'],
        ['https://é.example.com', '_c3_a9.example.com'],
        ['https://É.example.com', '_c3_89.example.com'],
        ['http://gitlab.example.com', ''],
        ['gitlab.example.com', ''],
        ['', ''],
    ]) {
        expect(pageOf(address), address).toBe(page);
    }
});

test('a system of their own is called by its server, whatever it says about itself', () => {
    const called = (provider: string, url: string | null) => calledBy({ provider, settings: { url } });
    expect(called('own_system', 'https://crm.example.com/mcp/desk')).toBe('crm.example.com');
    expect(called('own_system', null)).toBe('Your own system');
    expect(called('gitlab', 'https://git.example.com')).toBe('GitLab');
});
