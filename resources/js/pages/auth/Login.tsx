import { Form } from '@inertiajs/react';

import Entrance, { TextField, card, primary } from '../../components/auth/Entrance';
import { Icon, type IconName } from '../../components/icons';
import { DoorButton } from '../../components/people/OwnDoor';
import { type Door, doorNames } from '../../components/people/door';

const promises: { icon: IconName; text: string }[] = [
    { icon: 'rules', text: 'One set of rules for every agent and repository' },
    { icon: 'guard', text: 'Each agent runs in a sandbox, and Tollgate checks its work itself' },
    { icon: 'check', text: 'Only the exact change a person approved is delivered' },
];

export default function Login({
    sso,
    doors,
    passwords,
    fresh,
    program,
}: {
    sso: boolean;
    /** The company accounts people come in with. */
    doors: Door[];
    /** Whether anyone still gets in with a password. */
    passwords: boolean;
    fresh: boolean;
    program: string;
}) {
    return (
        <Entrance
            title="Log in"
            aside={
                <>
                    <h2 className="max-w-md text-4xl leading-tight font-semibold">
                        Agents write the code. You approve the exact change.
                    </h2>
                    <ul className="mt-8 space-y-4">
                        {promises.map((promise) => (
                            <li key={promise.icon} className="flex items-center gap-3 text-white/90">
                                <span className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-white/15">
                                    <Icon name={promise.icon} className="size-5" />
                                </span>
                                {promise.text}
                            </li>
                        ))}
                    </ul>
                </>
            }
        >
            {fresh && !sso && (
                <div className="mb-4 flex items-start gap-3 rounded-xl border-2 border-amber bg-white p-4 text-sm shadow-sm">
                    <span className="flex size-8 shrink-0 items-center justify-center rounded-full bg-amber text-ink">
                        <Icon name="terminal" />
                    </span>
                    <p>
                        <span className="font-medium">Nobody has an account here yet.</span> In a terminal, in the
                        folder Tollgate runs from, type{' '}
                        <code className="font-mono text-sign">{program} tollgate:setup</code> and open the link it
                        prints.
                    </p>
                </div>
            )}
            <div className={card}>
                <h1 className="text-xl font-semibold">Log in</h1>
                <p className="mt-1 mb-5 text-sm text-muted">Welcome back. Sign in to the console.</p>
                {doors.length > 0 && (
                    <>
                        <div className="space-y-3">
                            {doors.map((door) => (
                                <DoorButton key={door} door={door} href={`/auth/${door}/redirect`} wide>
                                    {`Sign in with ${doorNames[door]}`}
                                </DoorButton>
                            ))}
                        </div>
                        {passwords && (
                            <p className="my-5 flex items-center gap-3 text-sm text-muted">
                                <span aria-hidden="true" className="h-px flex-1 bg-rule" />
                                or with a password
                                <span aria-hidden="true" className="h-px flex-1 bg-rule" />
                            </p>
                        )}
                    </>
                )}
                {passwords && (
                    <Form action="/login" method="post" className="space-y-4">
                        {({ errors, processing }) => (
                            <>
                                <TextField
                                    name="email"
                                    label="Email"
                                    type="email"
                                    autoComplete="username"
                                    error={errors.email}
                                />
                                <TextField
                                    name="password"
                                    label="Password"
                                    type="password"
                                    autoComplete="current-password"
                                    error={errors.password}
                                />
                                <button type="submit" disabled={processing} className={primary}>
                                    Log in
                                </button>
                            </>
                        )}
                    </Form>
                )}
                {sso && (
                    <a
                        href="/auth/sso/redirect"
                        className={
                            passwords
                                ? 'mt-3 flex w-full items-center justify-center gap-2 rounded-lg border border-rule px-4 py-2.5 font-medium hover:bg-paper'
                                : primary
                        }
                    >
                        <Icon name="key" />
                        Sign in with single sign-on
                    </a>
                )}
            </div>
        </Entrance>
    );
}
