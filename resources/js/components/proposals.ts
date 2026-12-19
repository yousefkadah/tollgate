import type { ImprovementKind, Provider } from '../types';

/** What each kind of proposal adds, as a heading. */
export const kindLabels: Record<ImprovementKind, string> = {
    test: 'Regression test',
    alert: 'Alert',
    doc: 'Runbook',
};

/** What the rules give each kind, as the run page says it. */
export const kindPaths: Record<ImprovementKind, string> = {
    test: 'tests',
    alert: 'alerts',
    doc: 'runbooks',
};

const sources: Partial<Record<Provider, { label: string; signal: string; seen: string; read: string }>> = {
    sentry: {
        label: 'Sentry',
        signal: 'issue',
        seen: 'Resolved in Sentry',
        read: 'Tollgate wrote this from the error, where it happened, how often, and the application’s own stack frames. Variables, source lines, request data and users are never read. Error messages can carry text someone chose, so read it before starting.',
    },
    pagerduty: {
        label: 'PagerDuty',
        signal: 'incident',
        seen: 'Resolved in PagerDuty',
        read: 'Tollgate wrote this from the incident’s title, service, urgency and times, and whether a person or an integration opened it. Descriptions, notes, alert details and the people involved are never read. A title can come from an alert or an email anyone could send, so read it before starting.',
    },
    datadog: {
        label: 'Datadog',
        signal: 'monitor',
        seen: 'Fired and recovered in Datadog',
        read: 'Tollgate wrote this from the monitor’s name, type and query, and when it last fired. Its message, notification handles and creator are never read. Read it before starting.',
    },
};

/** Where a proposal came from, such as `Sentry issue API-3F`. */
export function signalName(provider: Provider, reference: string): string {
    const source = sources[provider];
    return source ? `${source.label} ${source.signal} ${reference}` : reference;
}

/** How the source saw the signal, such as `Resolved in Sentry`. */
export function seenIn(provider: Provider): string {
    return sources[provider]?.seen ?? 'Seen in production';
}

/** What Tollgate read from the source to write the task, and what it never read. */
export function whatWasRead(provider: Provider): string {
    return sources[provider]?.read ?? 'Read it before starting.';
}
