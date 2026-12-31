import { Form, Link, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import Layout from '../../components/Layout';
import { NewPassword, TextField } from '../../components/auth/Entrance';
import { Icon, type IconName } from '../../components/icons';
import OwnDoor from '../../components/people/OwnDoor';
import { PersonMark } from '../../components/people/Person';
import { type Door, type OwnAccount, doorNames } from '../../components/people/door';
import { type Role, roleNames } from '../../components/people/roles';
import Tokens, { type NewToken, type Token } from '../../components/you/Tokens';
import TwoSteps, { type On, type Pairing } from '../../components/you/TwoSteps';
import type { SharedProps } from '../../types';

interface Props {
    belongs: { id: number; name: string; role: Role }[];
    tokens: { token: Token; works: boolean }[];
    startsRuns: boolean;
    newToken: NewToken | null;
    spareCodes: string[] | null;
    pairing: Pairing | null;
    twoSteps: On | null;
    /** Whether an identity provider signs them in. */
    signsInElsewhere: boolean;
    /** Their company accounts, where those let people in. */
    doors: (OwnAccount & { door: Door })[];
    hasPassword: boolean;
    usualDays: number;
    longestDays: number;
}

export default function Index(props: Props) {
    const { belongs, signsInElsewhere, doors, hasPassword, twoSteps } = props;
    const { auth } = usePage<SharedProps>().props;
    const user = auth.user!;
    const own = hasPassword && !signsInElsewhere;
    const through = doors.find((one) => one.yours);
    return (
        <Layout title="Your sign-in">
            <div className="mb-6 flex items-center gap-4">
                <PersonMark id={user.id} name={user.name} />
                <div className="min-w-0">
                    <h1 className="truncate text-2xl font-semibold">{user.name}</h1>
                    <p className="truncate text-sm text-muted">
                        {user.email}
                        {belongs.map((one) => ` · ${roleNames[one.role]} in ${one.name}`).join('')}
                    </p>
                </div>
            </div>

            <div className="max-w-3xl space-y-6">
                <Way
                    elsewhere={through ? doorNames[through.door] : signsInElsewhere ? 'Your identity provider' : null}
                    second={twoSteps !== null}
                />
                {doors.map((one) => (
                    <Card key={one.door} icon="people" title={`Sign in with ${doorNames[one.door]}`}>
                        <OwnDoor door={one.door} account={one} />
                    </Card>
                ))}
                {own ? (
                    <>
                        <Card icon="lock" title="A second step">
                            <TwoSteps pairing={props.pairing} on={twoSteps} spareCodes={props.spareCodes} />
                        </Card>
                        <Card icon="edit" title="Your password">
                            <ChangePassword />
                        </Card>
                    </>
                ) : through ? null : (
                    <Card icon="key" title="Your password">
                        <p className="text-sm text-muted">
                            Your identity provider signs you in, so your password and its second step are kept there.
                        </p>
                    </Card>
                )}
                <Card icon="terminal" title="API tokens">
                    <Tokens
                        tokens={props.tokens}
                        made={props.newToken}
                        startsRuns={props.startsRuns}
                        usualDays={props.usualDays}
                        longestDays={props.longestDays}
                    />
                </Card>
                <p className="text-sm text-muted">
                    Looking for your ChatGPT or Claude plan?{' '}
                    <Link href="/accounts" className="text-sign hover:underline">
                        Your accounts
                    </Link>
                </p>
            </div>
        </Layout>
    );
}

function Card({ icon, title, children }: { icon: IconName; title: string; children: ReactNode }) {
    return (
        <section aria-label={title} className="rounded-xl border border-rule bg-white p-5 shadow-sm">
            <h2 className="mb-3 flex items-center gap-2.5 font-semibold">
                <span className="flex size-8 items-center justify-center rounded-lg bg-tint text-sign">
                    <Icon name={icon} />
                </span>
                {title}
            </h2>
            {children}
        </section>
    );
}

/** What stands between somebody and the approve button, as gates on a road. */
function Way({ elsewhere, second }: { elsewhere: string | null; second: boolean }) {
    const gates: { icon: IconName; title: string; closed: boolean }[] = elsewhere
        ? [{ icon: 'key', title: elsewhere, closed: true }]
        : [
              { icon: 'edit', title: 'Your password', closed: true },
              { icon: 'lock', title: second ? 'A code from your phone' : 'No second step', closed: second },
          ];
    return (
        <figure className="overflow-hidden rounded-xl border border-rule bg-white p-5 shadow-sm">
            <ol className="flex items-start" aria-label="How you get in">
                <Stop icon="people" title="Someone at the door" />
                {gates.map((gate) => (
                    <Stop key={gate.title} {...gate} gate />
                ))}
                <Stop icon="check" title="Approves as you" end />
            </ol>
            <figcaption className="mt-4 text-center text-sm text-muted">
                {elsewhere
                    ? `${elsewhere} is asked again after a while, so a removed account stops here too.`
                    : second
                      ? 'Somebody who learns your password still stands in front of a closed gate.'
                      : 'Whoever learns your password gets through. A second step closes the gate that is open.'}
            </figcaption>
        </figure>
    );
}

function Stop({
    icon,
    title,
    gate = false,
    closed = false,
    end = false,
}: {
    icon: IconName;
    title: string;
    gate?: boolean;
    /** Whether this gate stops somebody. */
    closed?: boolean;
    end?: boolean;
}) {
    const open = gate && !closed;
    return (
        <li className="relative flex min-w-0 flex-1 flex-col items-center gap-2 px-1 text-center">
            {(gate || end) && (
                <span
                    aria-hidden="true"
                    className="absolute top-5.5 right-[calc(50%+1.6rem)] w-[calc(100%-3.2rem)] border-t-2 border-dashed border-rule"
                />
            )}
            <span
                className={`relative flex size-11 items-center justify-center rounded-full border-2 ${
                    open
                        ? 'border-dashed border-amber bg-amber/15 text-ink'
                        : gate || end
                          ? 'border-sign bg-tint text-sign'
                          : 'border-rule bg-white text-muted'
                }`}
            >
                <Icon name={open ? 'unplug' : icon} className="size-5" />
            </span>
            <span className={`text-xs font-medium ${open ? '' : 'text-muted'}`}>{title}</span>
        </li>
    );
}

function ChangePassword() {
    return (
        <Form
            action="/you/password"
            method="put"
            options={{ preserveScroll: true }}
            resetOnSuccess
            resetOnError={['current_password']}
        >
            {({ errors, processing }) => (
                <div className="max-w-lg space-y-4">
                    <TextField
                        name="current_password"
                        label="The one you have now"
                        type="password"
                        autoComplete="current-password"
                        error={errors.current_password}
                    />
                    <NewPassword label="The new one" error={errors.password} />
                    <button
                        type="submit"
                        disabled={processing}
                        className="flex min-h-10 items-center gap-2 rounded-lg border border-rule px-4 text-sm font-medium hover:border-sign hover:text-sign disabled:opacity-60"
                    >
                        <Icon name="check" />
                        Change it
                    </button>
                    <p className="text-xs text-muted">You are logged out everywhere else.</p>
                </div>
            )}
        </Form>
    );
}
