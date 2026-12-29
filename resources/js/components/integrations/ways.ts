import { type IntegrationRow, type OnePress, services } from './services';

type Settings = Partial<IntegrationRow['settings']>;

/** Whether `url` is a server someone runs themselves, which knows only an app they made there. */
export function isOwnServer(provider: string, url: string | null | undefined): boolean {
    const { address } = services[provider];
    return Boolean(url?.trim() && address && !address.everyone && !address.found);
}

/** Whether people can allow Tollgate where a connection is, rather than only paste a token. */
export function canSignIn(provider: string, { url, email, signed_in }: Settings = {}): boolean {
    const { signIn } = services[provider];
    if (!signIn || signed_in || !url) return Boolean(signIn);
    // Every other Jira is a server of someone's own, which takes only a token.
    if (provider === 'jira')
        return Boolean(email) || /^https:\/\/[^/?#]+\.(atlassian\.net|jira\.com)([/?#]|$)/i.test(url);
    return signIn.sites?.some((site) => site.url === url) ?? true;
}

/** The one of several places a connection is for, such as `acme.atlassian.net` or an organization at Sentry. */
export function placeOf(provider: string, { url, organization }: Settings): string | undefined {
    if (!services[provider].signIn?.several) return undefined;
    return (provider === 'jira' ? url?.replace(/^https:\/\//, '') : organization) || undefined;
}

/** Whether a press goes straight to the service: nothing has to be set up or chosen first, or compared there. */
export function goesStraight(provider: string, onePress: OnePress | undefined, row?: IntegrationRow): boolean {
    const { signIn, address } = services[provider];
    if (!signIn || onePress !== 'back') return false;
    // Where an account is connected, it is known where that is.
    if (row) return canSignIn(provider, row.settings) && !isOwnServer(provider, row.settings.url);
    return !signIn.sites && (!address?.everyone || Boolean(address.found));
}
