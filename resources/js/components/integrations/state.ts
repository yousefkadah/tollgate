import type { IntegrationRow, Uses } from './services';

export type State = 'on' | 'stopped' | 'off';

/** Why a connection doesn't work, if it doesn't. */
export function problemOf(row: IntegrationRow | undefined): string | null {
    if (!row) return null;
    return row.has_token ? (row.settings.problem ?? null) : 'Its token is missing.';
}

export function stateOf(row: IntegrationRow | undefined): State {
    if (!row) return 'off';
    return problemOf(row) ? 'stopped' : 'on';
}

/** Whose connection it is, unless that is `said` already, and what it reaches, in one line. */
export function reached({ provider, settings }: IntegrationRow, said = false): string {
    const chosen =
        settings.repositories && (settings.repositories === 'all' ? 'all repositories' : 'the repositories you chose');
    // GitHub's own count says more than how they were picked.
    const whose = said ? null : (settings.account ?? settings.who);
    // Where a system of one's own describes itself is nothing people know.
    const at = provider === 'own_system' && settings.url ? new URL(settings.url).host : settings.url;
    return [whose, settings.reaches ?? chosen, at].filter(Boolean).join(' · ') || 'With a token';
}

/** The connected ones, with those that stopped first, since they need someone. */
export function inOrder(rows: IntegrationRow[], order: string[]): IntegrationRow[] {
    const rank = (row: IntegrationRow) => (stateOf(row) === 'stopped' ? 0 : order.length) + order.indexOf(row.provider);
    return rows.toSorted((a, b) => rank(a) - rank(b));
}

/** Whether tickets are what it is connected for. A code host has them besides. */
export const isTracker = (provider: string) => ['jira', 'linear', 'own_system'].includes(provider);

/**
 * What no longer works without `service`, and in which projects. Nobody can give a run a ticket of
 * a `tracker` any more, also if no project lately did. Tollgate writes nothing to one it only reads.
 */
export function losses(
    service: string,
    uses: Uses,
    tracker = false,
    readOnly = false,
): { ids: number[]; says: string }[] {
    const using = (purpose: Uses['projects'][number]['for'][number]) =>
        uses.projects.filter((project) => project.for.includes(purpose)).map((project) => project.id);
    const said = [
        {
            ids: using('code'),
            says: `No run starts from the code on ${service}, and no approved change is delivered there.`,
        },
        { ids: using('tickets'), says: `Marked tickets on ${service} start no runs.` },
        {
            ids: using('given'),
            says: readOnly
                ? `No run can be given a ticket from ${service}.`
                : `No run can be given a ticket from ${service}, and Tollgate writes nothing under the ones it was given.`,
        },
        { ids: using('signals'), says: `${service} leads to no new proposals.` },
    ].filter(({ ids }) => ids.length > 0);
    if (tracker && using('given').length === 0) {
        said.push({ ids: [], says: `No run can be given a ticket from ${service}. None was in the last 90 days.` });
    }
    if (uses.rules) {
        said.push({ ids: [], says: `Rules are no longer read from ${uses.rules}. Those in force stay in force.` });
    }
    return said;
}
