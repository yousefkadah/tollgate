import { useState } from 'react';

import { send, words } from '../api';
import type { EventKey } from '../events';
import type { OnePress } from '../integrations/services';
import { leaving } from '../leaving';

/** How an organization wants to share a channel. */
interface Shared {
    organization_id: number;
    name: string;
    team: string;
    events: EventKey[];
}

/**
 * What is saved of someone's changes before they leave for Slack, because it would be lost on the way. What they want
 * removed waits until they press Save.
 */
export const savedOnTheWay = <T extends { forget_slack: boolean; forget_teams: boolean }>(changed: T): T => ({
    ...changed,
    forget_slack: false,
    forget_teams: false,
});

/** Takes a person to Slack, where they choose a channel: their own, or one to share. */
export function useSlack(saveFirst: () => Promise<void>) {
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const choose = async (shared?: Shared) => {
        setBusy(true);
        setError(null);
        try {
            await saveFirst();
            const failed = 'Tollgate could not start this. Try again.';
            const { url } = await send('POST', '/notifications/slack', failed, shared ?? {});
            await leaving(() => window.location.assign(url as string));
        } catch (problem) {
            setError(words(problem));
        }
        // The page stays as it was for someone who comes back with the browser's button.
        setBusy(false);
    };
    return { choose, busy, error };
}

/** What a person should know before the channel's address goes through a server that isn't theirs. */
export function Relayed({ onePress }: { onePress: OnePress }) {
    if (onePress !== 'relayed') return null;
    return (
        <>
            {' '}
            Tollgate’s sign-in server passes the channel’s address on and doesn’t keep it. Messages go straight to
            Slack.
        </>
    );
}
