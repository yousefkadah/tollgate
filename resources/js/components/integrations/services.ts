export interface Organization {
    id: number;
    name: string;
}

export interface IntegrationRow {
    id: number;
    organization_id: number;
    provider: string;
    /** Whose account it is there, once the service said it. */
    account: string | null;
    settings: {
        url?: string | null;
        api_url?: string | null;
        email?: string | null;
        app_id?: string | null;
        installation_id?: string | null;
        organization?: string | null;
        /** Set when GitHub was connected with one click. */
        account?: string | null;
        repositories?: string | null;
        manage_url?: string | null;
        /** Whether someone allowed Tollgate there, instead of pasting a token. */
        signed_in?: boolean;
        client_id?: string | null;
        /** What the service last said: whose connection it is, what it reaches, and why it stopped. */
        who?: string | null;
        reaches?: string | null;
        checked_at?: string | null;
        problem?: string | null;
    };
    has_token: boolean;
    uses: Uses;
}

/** What works only while a service is connected. */
export interface Uses {
    projects: { id: number; name: string; for: ('code' | 'tickets' | 'given' | 'signals')[] }[];
    /** The repository the rules are read from. */
    rules: string | null;
}

/** A project on a code host that goes through no account. */
export interface Waiting {
    id: number;
    name: string;
    organization_id: number;
    provider: string;
    repo: string;
}

/** What is asked of someone whose sign-in reaches several places: which one Tollgate may use. */
export interface Question {
    organization_id: number;
    provider: string;
    choices: { id: string; name: string }[];
    /** The place they named or had so far, if this sign-in doesn't reach it. */
    missing: string | null;
    /** The choices that are connected and work. */
    in_use: string[];
}

/**
 * How someone allows Tollgate where it is known: the service sends them back, it does that by way of Tollgate's
 * sign-in server, or they allow a code there.
 */
export type OnePress = 'back' | 'relayed' | 'code';

/** A GitHub App that was made, but is on no repository yet. */
export interface GithubSetup {
    id: number;
    organization_id: number;
    slug: string;
    owner: string;
    /** The page that puts it on repositories, at the GitHub that made it. */
    install_url: string;
}

export interface Service {
    name: string;
    /** Its name in the middle of a sentence, if that differs. */
    within?: string;
    /** What Tollgate uses it for. */
    purpose: string;
    /** Whether Tollgate only ever reads it. */
    readOnly?: boolean;
    /** The address field: asked first where every customer has their own, else only for a server of one's own. */
    address?: {
        label: string;
        placeholder: string;
        everyone?: boolean;
        /** Whether a sign-in finds it by itself, so only a token needs it. */
        found?: boolean;
        hint?: string;
    };
    /** The service's own page for making the token, given the address as typed so far. */
    make: { label: string; at: (address: string) => string | null }[];
    /** What to press and pick there. */
    how: string;
    token: string;
    /** For a service where people can allow Tollgate, instead of pasting a token. */
    signIn?: {
        /** Whose page that is, if it isn't called like the service. */
        on?: string;
        /** Whether an app someone made there themselves is allowed with a code, instead of sending them back. */
        code?: boolean;
        /** Whether an app needs a secret there. So a sign-in is offered only where Tollgate has an app. */
        secret?: boolean;
        /** What someone needs there, where that page doesn't say it and leaves them stuck. */
        needs?: string;
        /** With whose eyes Tollgate reads there, where that decides what a whole team can choose from. */
        sees?: string;
        /** What one sign-in can reach several of, and how to reach another one there. Tollgate asks which it may use. */
        several?: { one: string; another: string };
        /** Its sites, each a world of its own. A person picks the one they use. */
        sites?: { name: string; url: string }[];
        /** How to make Tollgate's app there, where Tollgate has none and the service doesn't take it in by itself. */
        app?: {
            label: string;
            at: (address: string) => string;
            how: string;
            /** What its form asks for, beside the name and the address to come back to. */
            permissions: string;
            /** What the service calls the app's ID. */
            id: string;
        };
    };
}

/** An address as typed, once it is one. */
export const https = (address: string) => {
    const typed = address.trim().replace(/\/+$/, '');
    return typed.startsWith('https://') && typed.length > 'https://'.length ? typed : null;
};

export const services: Record<string, Service> = {
    github: {
        name: 'GitHub',
        purpose: 'Repositories, tickets and draft pull requests',
        address: { label: 'Server address', placeholder: 'https://github.example.com' },
        make: [
            {
                label: 'Open GitHub’s token form',
                // A fine-grained token with what Tollgate needs filled in.
                at: () =>
                    `https://github.com/settings/personal-access-tokens/new?${new URLSearchParams({
                        name: 'Tollgate',
                        description: 'Lets Tollgate read a repository and open draft pull requests',
                        contents: 'write',
                        pull_requests: 'write',
                        statuses: 'write',
                        issues: 'write',
                        actions: 'read',
                    })}`,
            },
        ],
        how: 'The permissions are filled in. Under Repository access, pick the repositories Tollgate may use.',
        token: 'Token',
    },
    gitlab: {
        name: 'GitLab',
        purpose: 'Repositories, tickets and draft merge requests',
        address: { label: 'Server address', placeholder: 'https://gitlab.example.com' },
        make: [
            {
                label: 'Open GitLab’s token form',
                at: (address) =>
                    `${https(address) ?? 'https://gitlab.com'}/-/user_settings/personal_access_tokens?name=Tollgate&scopes=api`,
            },
        ],
        how: 'The name and the one permission it needs, api, are filled in. Press the button to create it.',
        token: 'Access token',
        signIn: {
            app: {
                label: 'Open GitLab’s applications',
                at: (address) => `${https(address) ?? 'https://gitlab.com'}/-/user_settings/applications`,
                how: 'Press Add new application, fill in these, and untick Confidential.',
                permissions: 'api',
                id: 'Application ID',
            },
        },
    },
    azure_devops: {
        name: 'Azure DevOps',
        purpose: 'Repositories and draft pull requests',
        address: { label: 'Your organization’s address', placeholder: 'https://dev.azure.com/contoso', everyone: true },
        make: [
            {
                label: 'Open Azure DevOps’ tokens',
                at: (address) => {
                    const own = https(address);
                    return own && `${own}/_usersSettings/tokens`;
                },
            },
        ],
        how: 'Press New Token. Under Code, tick Read & write and Status.',
        token: 'Personal access token',
        signIn: {
            app: {
                label: 'Open Microsoft Entra',
                at: () => 'https://entra.microsoft.com/#view/Microsoft_AAD_RegisteredApps/CreateApplicationBlade',
                how: 'Register an app for accounts in any organizational directory. Add the platform “Mobile and desktop applications” with this address, and the Azure DevOps permissions.',
                permissions: 'vso.code_write, vso.code_status',
                id: 'Application (client) ID',
            },
        },
    },
    bitbucket: {
        name: 'Bitbucket Cloud',
        purpose: 'Repositories and draft pull requests',
        make: [
            {
                label: 'Open Atlassian’s API tokens',
                at: () => 'https://id.atlassian.com/manage-profile/security/api-tokens',
            },
        ],
        how: 'Press Create API token with scopes, choose Bitbucket, and allow reading and writing repositories and pull requests.',
        token: 'API token or access token',
        signIn: {
            on: 'Bitbucket',
            secret: true,
            several: { one: 'workspace', another: 'log in to Bitbucket with the account that is in it' },
        },
    },
    jira: {
        name: 'Jira',
        purpose: 'Issues a run can start from',
        address: {
            label: 'Your site’s address',
            placeholder: 'https://acme.atlassian.net',
            everyone: true,
            found: true,
        },
        make: [
            {
                label: 'Open Atlassian’s API tokens',
                at: () => 'https://id.atlassian.com/manage-profile/security/api-tokens',
            },
        ],
        how: 'Press Create API token. On a Jira server of your own, make a personal access token in your profile there instead.',
        token: 'API token',
        signIn: {
            on: 'Atlassian',
            needs: 'If Atlassian’s page lists no site, your account there has no Jira. Sign in with the one that does.',
            several: { one: 'site', another: 'choose it on Atlassian’s page' },
        },
    },
    linear: {
        name: 'Linear',
        purpose: 'Issues a run can start from',
        make: [{ label: 'Open Linear’s API keys', at: () => 'https://linear.app/settings/account/security' }],
        how: 'Under Personal API keys, make a new key that can read and write: Tollgate comments on the issue.',
        token: 'API key',
        signIn: {
            app: {
                label: 'Open Linear’s new app form',
                at: () => 'https://linear.app/settings/api/applications/new',
                how: 'Fill in these and press Create. Tollgate doesn’t need the client secret it shows.',
                permissions: 'read, write',
                id: 'Client ID',
            },
        },
    },
    own_system: {
        name: 'Your own system',
        within: 'your own system',
        purpose: 'Tickets and tasks from a CRM or tracker you built',
        readOnly: true,
        address: {
            label: 'Where it describes its API, or its server for AI tools',
            placeholder: 'https://crm.example.com/openapi.json',
            everyone: true,
            hint: 'Whoever runs your system knows it. It often ends in openapi.json or /mcp.',
        },
        make: [],
        how: 'In your system, make a key for its API or for AI tools. Tollgate sees what the key’s owner sees, so take someone who sees the team’s tasks.',
        token: 'Key',
        signIn: {
            on: 'your system',
            sees: 'Tollgate shows your team the tasks you may see there, so let someone connect it who sees them all.',
        },
    },
    sentry: {
        name: 'Sentry',
        purpose: 'Resolved errors propose regression tests',
        readOnly: true,
        address: { label: 'Server address', placeholder: 'https://sentry.example.com' },
        make: [
            {
                label: 'Open Sentry’s tokens',
                at: (address) => `${https(address) ?? 'https://sentry.io'}/settings/account/api/auth-tokens/`,
            },
        ],
        how: 'Press Create New Token. Set Project, Issue & Event and Organization to Read, and nothing to write.',
        token: 'Auth token',
        signIn: {
            code: true,
            several: { one: 'organization', another: 'switch to your account for it on Sentry’s page' },
            app: {
                label: 'Open Sentry’s applications',
                at: (address) => `${https(address) ?? 'https://sentry.io'}/settings/account/api/applications/`,
                how: 'Press Create New Application and choose a public one, which has no secret.',
                permissions: 'org:read, project:read, event:read',
                id: 'Client ID',
            },
        },
    },
    pagerduty: {
        name: 'PagerDuty',
        purpose: 'Incidents propose alerts and runbooks',
        readOnly: true,
        address: { label: 'API address', placeholder: 'https://api.eu.pagerduty.com', found: true },
        make: [
            {
                label: 'See where PagerDuty keeps them',
                at: () => 'https://docs.pagerduty.com/account-admin/api-access-keys',
            },
        ],
        how: 'In PagerDuty, open Integrations, then API Access Keys. Create a key and tick Read-only.',
        token: 'REST API key',
        signIn: {
            app: {
                label: 'See how PagerDuty does it',
                at: () => 'https://docs.pagerduty.com/developer/register-an-app',
                how: 'In PagerDuty, open Integrations, Developer Tools, then App Registration, and press New App. Under Functionality add OAuth, choose Scoped OAuth and untick Confidential client. A manager or administrator can do this.',
                permissions: 'incidents.read, services.read',
                id: 'Client ID',
            },
        },
    },
    datadog: {
        name: 'Datadog',
        purpose: 'Monitors that fired propose runbooks',
        readOnly: true,
        address: {
            label: 'The Datadog site you sign in to',
            placeholder: 'https://app.datadoghq.com',
            everyone: true,
        },
        make: [
            {
                label: 'Open API keys',
                at: (address) => `${https(address) ?? 'https://app.datadoghq.com'}/organization-settings/api-keys`,
            },
            {
                label: 'Open application keys',
                at: (address) =>
                    `${https(address) ?? 'https://app.datadoghq.com'}/organization-settings/application-keys`,
            },
        ],
        how: 'Make one of each. The application key needs only monitors_read.',
        token: 'API key',
        signIn: {
            sites: [
                { name: 'United States', url: 'https://app.datadoghq.com' },
                { name: 'United States 3', url: 'https://us3.datadoghq.com' },
                { name: 'United States 5', url: 'https://us5.datadoghq.com' },
                { name: 'Europe', url: 'https://app.datadoghq.eu' },
                { name: 'United Kingdom', url: 'https://uk1.datadoghq.com' },
                { name: 'Japan', url: 'https://ap1.datadoghq.com' },
                { name: 'Australia', url: 'https://ap2.datadoghq.com' },
            ],
        },
    },
};

export const families: { label: string; note: string; services: string[] }[] = [
    {
        label: 'Other code hosts',
        note: 'Where runs start from and approved changes are delivered',
        services: ['gitlab', 'azure_devops', 'bitbucket'],
    },
    { label: 'Trackers', note: 'Tickets a run can start from', services: ['jira', 'linear', 'own_system'] },
    {
        label: 'Production signals',
        note: 'Tollgate only reads these, to propose improvements',
        services: ['sentry', 'pagerduty', 'datadog'],
    },
];
