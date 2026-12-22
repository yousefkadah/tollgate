import { router } from '@inertiajs/react';

import type { IntegrationRow } from './services';

/** Forgets a connection, once the person is sure. */
export default function Disconnect({ row, name }: { row: IntegrationRow; name: string }) {
    const disconnect = () => {
        const app = row.settings.manage_url
            ? ' The app itself stays on GitHub until you delete it there.'
            : row.settings.signed_in
              ? ` ${name} still lists Tollgate as allowed until you remove it there.`
              : '';
        const sure = `Disconnect ${name}? Tollgate deletes its token, and projects there stop working until you connect it again.${app}`;
        if (window.confirm(sure)) router.delete(`/integrations/${row.id}`, { preserveScroll: true });
    };
    return (
        <button type="button" onClick={disconnect} className="text-sm text-muted hover:text-stop hover:underline">
            Disconnect
            <span className="sr-only"> {name}</span>
        </button>
    );
}
