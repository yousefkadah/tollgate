import { useState } from 'react';

import { words } from '../api';
import { type IntegrationRow, services } from './services';
import { signIn } from './SignIn';

/** Goes straight to a service that has Tollgate's app, or opens the panel that connects it. */
export function useConnect({
    provider,
    organization,
    row,
    registered,
    open,
}: {
    provider: string;
    organization: number;
    row?: IntegrationRow;
    /** Whether Tollgate has an app there. */
    registered: boolean;
    open: (provider: string, row?: IntegrationRow) => void;
}) {
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const { app, address } = services[provider];
    const straight = app && registered && !address?.everyone && !app.code && !row?.settings.url;
    const connect = async () => {
        if (!straight) return open(provider, row);
        setBusy(true);
        setError(null);
        try {
            await signIn(organization, provider, { integration_id: row?.id });
        } catch (failed) {
            setError(words(failed));
        }
        setBusy(false);
    };
    return { connect, busy, error };
}
