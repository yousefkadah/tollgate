import { Form, Link } from '@inertiajs/react';

import Entrance, { NewPassword, TextField, card, primary } from '../../components/auth/Entrance';
import { Icon } from '../../components/icons';
import { Doors } from '../../components/people/RoleCards';
import { type May, aRole, roleNotes } from '../../components/people/roles';

interface Invitation {
    organization: string;
    email: string;
    may: May;
    asked_by: string | null;
    /** Whoever agreed that they join, and has a code for them. */
    code_from: string | null;
    until: string;
    secret: string;
    /** Whether they make an account, log in to theirs, or may join at once. */
    account: 'yours' | 'other' | 'log_in' | 'new';
}

export default function Join({ invitation }: { invitation: Invitation | null }) {
    if (!invitation) {
        return (
            <Entrance
                title="This link has ended"
                aside={
                    <h2 className="max-w-md text-4xl leading-tight font-semibold">Links let one person in, once.</h2>
                }
            >
                <div className={card}>
                    <h1 className="text-xl font-semibold">This link doesn&apos;t work anymore</h1>
                    <p className="mt-2 text-sm text-muted">
                        It was used, it was replaced or it ended. Ask whoever sent it for a new one.
                    </p>
                    <Link href="/login" className="mt-4 inline-block text-sm font-medium text-sign hover:underline">
                        Log in instead
                    </Link>
                </div>
            </Entrance>
        );
    }
    const { organization, email, may, asked_by: askedBy, code_from: codeFrom, secret, account } = invitation;
    const action = `/join/${secret}`;
    return (
        <Entrance
            title={`Join ${organization}`}
            aside={
                <>
                    <h2 className="max-w-md text-4xl leading-tight font-semibold break-words">
                        {askedBy ?? 'Someone'} asks you to join {organization}
                    </h2>
                    <p className="mt-4 max-w-md text-white/80">
                        AI agents write code here, inside limits people set. What you may do depends on your role.
                    </p>
                </>
            }
        >
            <div className={`${card} space-y-5`}>
                <div>
                    <h1 className="text-xl font-semibold break-words">Join {organization}</h1>
                    <p className="mt-1 text-sm break-words text-muted">
                        {email}, as {aRole(may.role)}. {roleNotes[may.role]}
                    </p>
                </div>
                <Doors may={may} narrow />
                {account === 'new' && (
                    <Form action={action} method="post" className="space-y-4 border-t border-rule pt-5">
                        {({ errors, processing }) => (
                            <>
                                <input type="email" autoComplete="username" value={email} readOnly hidden />
                                <TextField
                                    name="name"
                                    label="Your name"
                                    autoComplete="name"
                                    maxLength={255}
                                    error={errors.name}
                                />
                                <NewPassword error={errors.password} />
                                {codeFrom && <Code from={codeFrom} error={errors.code} />}
                                <button type="submit" disabled={processing} className={primary}>
                                    Join
                                    <Icon name="arrow" />
                                </button>
                            </>
                        )}
                    </Form>
                )}
                {account === 'yours' && (
                    <Form action={action} method="post" className="space-y-4">
                        {({ errors, processing }) => (
                            <>
                                {codeFrom && <Code from={codeFrom} error={errors.code} />}
                                <button type="submit" disabled={processing} className={primary}>
                                    Join
                                    <Icon name="arrow" />
                                </button>
                            </>
                        )}
                    </Form>
                )}
                {account === 'log_in' && (
                    <div className="border-t border-rule pt-5">
                        <p className="mb-3 text-sm">You have an account with this address already.</p>
                        <Link href="/login" className={primary}>
                            Log in to join
                        </Link>
                    </div>
                )}
                {account === 'other' && (
                    <div className="border-t border-rule pt-5 text-sm">
                        <p className="mb-3">
                            You are logged in as someone else. Log out, then open this link again as {email}.
                        </p>
                        <Form action="/logout" method="post">
                            <button type="submit" className={primary}>
                                Log out
                            </button>
                        </Form>
                    </div>
                )}
            </div>
        </Entrance>
    );
}

/** The second half of the way in, which the link alone doesn't give. */
function Code({ from, error }: { from: string; error?: string }) {
    return (
        <div className="rounded-xl border border-amber bg-amber/10 p-4">
            <p className="mb-3 flex items-start gap-2 text-sm">
                <Icon name="key" className="mt-0.5 size-4 shrink-0" />
                <span>
                    {from} agreed that you join and has a code for you. If they didn&apos;t tell you, ask them for it.
                </span>
            </p>
            <TextField
                name="code"
                label="Their code"
                autoComplete="off"
                autoCapitalize="none"
                spellCheck={false}
                placeholder="xxxxx-xxxxx"
                error={error}
            />
        </div>
    );
}
