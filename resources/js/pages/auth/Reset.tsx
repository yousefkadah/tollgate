import { Form, usePage } from '@inertiajs/react';

import Entrance, { NewPassword, card, primary } from '../../components/auth/Entrance';

/** A new password, for whoever holds the link `tollgate:reset-password` prints. */
export default function Reset({ email }: { email: string }) {
    // The link's signature covers the form too, so it is sent back to the same address.
    const { url } = usePage();
    return (
        <Entrance
            title="A new password"
            aside={
                <h2 className="max-w-md text-4xl leading-tight font-semibold">
                    Choose a new password. The old one stops working.
                </h2>
            }
        >
            <Form action={url} method="post" className={card}>
                {({ errors, processing }) => (
                    <div className="space-y-4">
                        <div>
                            <h1 className="text-xl font-semibold">A new password</h1>
                            <p className="mt-1 text-sm break-words text-muted">For {email}. This link works once.</p>
                        </div>
                        <input type="email" autoComplete="username" value={email} readOnly hidden />
                        <NewPassword error={errors.password} />
                        <button type="submit" disabled={processing} className={primary}>
                            Save it
                        </button>
                    </div>
                )}
            </Form>
        </Entrance>
    );
}
