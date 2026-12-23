import type { PolicyCodeHost } from '../../types';

/** An account Tollgate is connected to on a code host. */
export interface Account {
    id: number;
    host: PolicyCodeHost;
    /** Its name there, once the service said it. */
    account: string | null;
}

export const codeHostNames: Record<PolicyCodeHost, string> = {
    github: 'GitHub',
    gitlab: 'GitLab',
    azure_devops: 'Azure DevOps',
    bitbucket: 'Bitbucket',
};

export const isCodeHost = (provider: string): provider is PolicyCodeHost => provider in codeHostNames;

/** What to call an account among `all`: its service, and whose it is where there are several. */
export function called({ id, host, account }: Account, all: Account[]): string {
    const alone = !all.some((other) => other.host === host && other.id !== id);
    return alone ? codeHostNames[host] : `${codeHostNames[host]} · ${account ?? `account ${id}`}`;
}

/** Names in a sentence: "dev", "dev and acme", "dev, acme and lab". */
export function together(names: string[]): string {
    if (names.length < 2) return names.join('');
    return `${names.slice(0, -1).join(', ')} and ${names.at(-1)}`;
}
