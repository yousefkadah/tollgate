import type { Blocked, Improvement, ImprovementKind, Provider } from '../types';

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

/** Where someone clears the way for a proposal nobody could write, and what they do there. */
export function wayOut({ rule_set, tests_only }: Blocked): { href: string; text: string } {
    if (rule_set === null) return { href: '/rule-sets', text: 'Look at the rules' };
    const form = `/rule-sets/${rule_set}/versions/create`;
    return tests_only
        ? { href: `${form}?turn_on=test_writer`, text: 'Let a test writer in' }
        : { href: `${form}?from=waiting`, text: 'Change the rules' };
}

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

/** The service a proposal came from, such as `Sentry`. */
export function sourceName(provider: Provider): string {
    return sources[provider]?.label ?? provider;
}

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

/** A length of time in minutes, such as `12 minutes` or `1.5 hours`. */
export function minutes(total: number): string {
    if (total < 60) return `${total} minute${total === 1 ? '' : 's'}`;
    if (total < 1440) return `${Number((total / 60).toFixed(1))} hours`;
    return `${Number((total / 1440).toFixed(1))} days`;
}

type FollowedUp = Pick<
    Improvement,
    'kind' | 'provider' | 'outcome' | 'came_back_at' | 'resolve_minutes_before' | 'resolve_minutes_after'
>;

/** What the follow-up found two weeks after the change merged, in a sentence. */
export function followUp(improvement: FollowedUp): string {
    const source = sources[improvement.provider]?.label ?? 'The source';
    const when = improvement.came_back_at ? new Date(improvement.came_back_at).toLocaleDateString() : '';
    const { resolve_minutes_before: before, resolve_minutes_after: after } = improvement;
    const resolved =
        before === null
            ? ''
            : after === null
              ? ` The first time it took ${minutes(before)} to resolve.`
              : ` It took ${minutes(after)} to resolve, against ${minutes(before)} the first time.`;
    if (improvement.outcome === null) {
        return `Two weeks after the change merges, Tollgate asks ${source} once whether this came back.`;
    }
    const back = improvement.outcome === 'came_back';
    if (improvement.kind === 'test') {
        return back
            ? `Sentry saw this error again on ${when}, after the change merged.`
            : 'Sentry hasn’t seen this error since the change merged.';
    }
    if (improvement.kind === 'alert') {
        return back
            ? `A person reported another incident on this service on ${when}, after the change merged: something still reached people before monitoring did.`
            : 'No person has reported an incident on this service since the change merged.';
    }
    if (improvement.provider === 'datadog') {
        return back
            ? `The monitor fired again on ${when}, after the change merged.`
            : 'The monitor hasn’t fired since the change merged.';
    }
    return back
        ? `The same incident opened again on ${when}, after the change merged.${resolved}`
        : `The incident hasn’t opened again since the change merged.${resolved}`;
}
