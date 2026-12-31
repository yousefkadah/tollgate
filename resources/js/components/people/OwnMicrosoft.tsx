import { Form } from '@inertiajs/react';

import { TextField } from '../auth/Entrance';
import { Icon } from '../icons';
import { Logo } from '../logos';

/** How far the company's Microsoft is: on, tried and waiting for a second person, set up, or off. */
export type MicrosoftState = 'on' | 'waits' | 'untried' | 'off';

/** What the link to its page says. */
export const microsoftAction: Record<MicrosoftState, string> = {
    on: 'Settings',
    waits: 'Look at it',
    untried: 'Try it',
    off: 'Set it up',
};

export interface OwnAccount {
    /** Whether they sign in with Microsoft already. */
    yours: boolean;
    /** The account they just signed in to there. */
    proven: { name: string; email: string } | null;
    /** Why they can't, if they can't. */
    refused: string | null;
}

/** Someone's own way in: they show which account is theirs, and say that it is. */
export default function OwnMicrosoft({ account }: { account: OwnAccount }) {
    if (account.yours) {
        return (
            <p className="flex items-center gap-2 text-sm">
                <Icon name="check" className="size-4 shrink-0 text-sign" />
                You sign in with Microsoft. Your password and its second step are kept there.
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
                <MicrosoftButton href="/you/microsoft">Connect my Microsoft account</MicrosoftButton>
            </>
        );
    }
    return (
        <Form
            action="/you/microsoft"
            method="post"
            options={{ preserveScroll: true }}
            resetOnError
            className="max-w-md space-y-4"
        >
            {({ errors, processing }) => (
                <>
                    <p className="text-sm">
                        You signed in there as <span className="font-medium">{account.proven!.name}</span>,{' '}
                        <span className="break-all">{account.proven!.email}</span>. Is that your way in from now on?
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
                            href="/you/microsoft"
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

/** A plain link in a button's clothes: it leaves for Microsoft, which a page can't load inside itself. */
export function MicrosoftButton({ href, wide = false, children }: { href: string; wide?: boolean; children: string }) {
    return (
        <a
            href={href}
            className={`inline-flex min-h-11 items-center justify-center gap-3 rounded-lg border border-muted/60 bg-white px-5 font-medium text-ink shadow-sm hover:border-sign hover:bg-paper ${wide ? 'w-full' : ''}`}
        >
            <Logo service="microsoft" name="" size="size-5" bare />
            {children}
        </a>
    );
}
