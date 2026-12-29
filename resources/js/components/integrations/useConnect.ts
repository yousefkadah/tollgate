import { useState } from 'react';

import { words } from '../api';
import type { IntegrationRow, OnePress } from './services';
import { signIn } from './SignIn';
import { goesStraight } from './ways';

/** Goes straight to a service where one press is enough, or opens the panel that connects it. */
export function useConnect({
    provider,
    organization,
    row,
    onePress,
    open,
}: {
    provider: string;
    organization: number;
    row?: IntegrationRow;
    /** Set where the service knows Tollgate, or takes it in by itself. */
    onePress: OnePress | undefined;
    open: (provider: string, row?: IntegrationRow) => void;
}) {
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const straight = goesStraight(provider, onePress, row);
    const connect = async () => {
        if (!straight) return open(provider, row);
        setBusy(true);
        setError(null);
        try {
            await signIn(organization, provider, { url: row?.settings.url ?? undefined, integration_id: row?.id });
        } catch (failed) {
            setError(words(failed));
        }
        setBusy(false);
    };
    return { connect, straight, busy, error };
}
