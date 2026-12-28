import { expect, test } from 'vite-plus/test';

import type { IntegrationRow } from './services';
import { canSignIn, goesStraight } from './ways';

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
    expect(canSignIn('jira', cloud)).toBe(true);
    expect(goesStraight('jira', 'back', row('jira', cloud))).toBe(true);
    // What the setup helper filled in, before anyone connected it.
    expect(canSignIn('jira', { url: 'https://acme.atlassian.net/' })).toBe(true);
    expect(canSignIn('jira', { url: 'https://acme.atlassian.net/jira/projects?page=2' })).toBe(true);
    const own = { url: 'https://jira.example.com' };
    expect(canSignIn('jira', own)).toBe(false);
    expect(canSignIn('jira', { url: 'https://jira.example.com/acme.atlassian.net' })).toBe(false);
    expect(goesStraight('jira', 'back', row('jira', own))).toBe(false);
    // A government's site takes only keys.
    expect(canSignIn('datadog', { url: 'https://app.ddog-gov.com' })).toBe(false);
    expect(canSignIn('datadog', { url: 'https://us5.datadoghq.com' })).toBe(true);
    expect(canSignIn('datadog')).toBe(true);
    expect(canSignIn('bitbucket')).toBe(false);
});
