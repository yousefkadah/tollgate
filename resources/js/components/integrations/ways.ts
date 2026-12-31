import { nameAt } from './known';
import { type IntegrationRow, type OnePress, services } from './services';

type Settings = Partial<IntegrationRow['settings']>;

/** `your system` at the start of a sentence. */
export const capital = (words: string) => words.charAt(0).toUpperCase() + words.slice(1);

/**
 * What a connection is called: its service, or for a system they built themselves the name it was given here, or its
 * server. What such a system calls itself could be anything.
 */
export function calledBy({ provider, settings: { url } }: Pick<IntegrationRow, 'provider' | 'settings'>): string {
    const system = provider === 'own_system' && (nameAt(url) ?? url?.replace(/^https:\/\//, '').split('/')[0]);
    return system || services[provider].name;
}

/** Whether `url` is a server someone runs themselves, which knows only an app they made there. */
export function isOwnServer(provider: string, url: string | null | undefined): boolean {
    const { address } = services[provider];
    return Boolean(url?.trim() && address && !address.everyone && !address.found);
}

/**
 * What the page is called that only the server at `address` sends people back to, or nothing until that is an address.
 * Tollgate's core names it (`page_of` in `connect.rs`), and this is the same rule.
 */
export function pageOf(address: string): string {
    const [, server = ''] = /^https:\/\/([^/?#]*)/.exec(address.trim()) ?? [];
    const named = (byte: number) => {
        const letter = String.fromCharCode(byte).toLowerCase();
        return /[a-z0-9.-]/.test(letter) ? letter : `_${byte.toString(16).padStart(2, '0')}`;
    };
    return Array.from(new TextEncoder().encode(server), named).join('');
}

/** Whether people can allow Tollgate where a connection is, rather than only paste a token. */
export function canSignIn(
    provider: string,
    onePress: OnePress | undefined,
    { url, email, signed_in }: Settings = {},
): boolean {
    const { signIn } = services[provider];
    if (!signIn || (signIn.secret && !onePress)) return false;
    if (signed_in || !url) return true;
    // Every other Jira is a server of someone's own, which takes only a token.
    if (provider === 'jira')
        return Boolean(email) || /^https:\/\/[^/?#]+\.(atlassian\.net|jira\.com)([/?#]|$)/i.test(url);
    return signIn.sites?.some((site) => site.url === url) ?? true;
}

/** The one of several places a connection is for: a Jira's address, or the organization's or workspace's name. */
export function placeOf(provider: string, { url, organization }: Settings): string | undefined {
    if (!services[provider].signIn?.several) return undefined;
    return (provider === 'jira' ? url?.replace(/^https:\/\//, '') : organization) || undefined;
}

/** Whether a press goes straight to the service: nothing has to be set up or chosen first, or compared there. */
export function goesStraight(provider: string, onePress: OnePress | undefined, row?: IntegrationRow): boolean {
    const { signIn, address } = services[provider];
    if (!signIn || !onePress || onePress === 'code') return false;
    // Where an account is connected, it is known where that is.
    if (row) return canSignIn(provider, onePress, row.settings) && !isOwnServer(provider, row.settings.url);
    return !signIn.sites && (!address?.everyone || Boolean(address.found));
}
