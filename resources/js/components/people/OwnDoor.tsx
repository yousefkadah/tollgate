import { Form } from '@inertiajs/react';

import { TextField } from '../auth/Entrance';
import { Icon } from '../icons';
import { Logo } from '../logos';
import { type Door, type OwnAccount, account as known, doorNames } from './door';

/** Someone's own way in: they show which account is theirs, and say that it is. */
export default function OwnDoor({ door, account }: { door: Door; account: OwnAccount }) {
    const name = doorNames[door];
    if (account.yours) {
        return (
            <p className="flex items-center gap-2 text-sm">
                <Icon name="check" className="size-4 shrink-0 text-sign" />
                You sign in with {name}. Your password and its second step are kept there.
            </p>
        );
    }
    if (account.refused) return <p className="text-sm">{account.refused}</p>;
    if (!account.proven) {
        return (
            <>
                <p className="mb-3 text-sm text-muted">
                    Sign in there once, so Tollgate learns which account is yours. You come straight back.
                </p>
                <DoorButton door={door} href={`/you/${door}`}>{`Connect my ${name} account`}</DoorButton>
            </>
        );
    }
    return (
        <Form
            action={`/you/${door}`}
            method="post"
            options={{ preserveScroll: true }}
            resetOnError
            className="max-w-md space-y-4"
        >
            {({ errors, processing }) => (
                <>
                    <p className="text-sm">
                        You signed in there as <span className="font-medium">{account.proven!.name}</span>,{' '}
                        <span className="break-all">{known(account.proven!)}</span>. Is that your way in from now on?
                        Your password here stops working then.
                    </p>
                    <TextField
                        name="current_password"
                        label="Your Tollgate password, a last time"
                        type="password"
                        autoComplete="current-password"
                        error={errors.current_password}
                    />
                    <div className="flex flex-wrap gap-2">
                        <button
                            type="submit"
                            disabled={processing}
                            className="flex min-h-10 items-center gap-2 rounded-lg bg-sign px-5 text-sm font-medium text-white shadow-sm hover:bg-sign-deep disabled:opacity-60"
                        >
                            <Icon name="check" />
                            Yes, that’s me
                        </button>
                        <a
                            href={`/you/${door}`}
                            className="flex min-h-10 items-center rounded-lg px-4 text-sm font-medium text-muted hover:text-ink"
                        >
                            Use another account
                        </a>
                    </div>
                </>
            )}
        </Form>
    );
}

/** A plain link in a button's clothes: it leaves for the service, which a page can't load inside itself. */
export function DoorButton({
    door,
    href,
    wide = false,
    children,
}: {
    door: Door;
    href: string;
    wide?: boolean;
    children: string;
}) {
    return (
        <a
            href={href}
            className={`inline-flex min-h-11 items-center justify-center gap-3 rounded-lg border border-muted/60 bg-white px-5 font-medium text-ink shadow-sm hover:border-sign hover:bg-paper ${wide ? 'w-full' : ''}`}
        >
            <Logo service={door} name="" size="size-5" bare />
            {children}
        </a>
    );
}
