import { Form, Head, usePage } from '@inertiajs/react';
import { useState } from 'react';

import { Icon, type IconName } from '../../components/icons';
import { Logo } from '../../components/logos';
import { Switch } from '../../components/rules/fields';

const steps: { icon: IconName; label: string; note: string }[] = [
    { icon: 'key', label: 'Your account', note: 'You hold every role: you set the rules and approve the changes.' },
    { icon: 'folder', label: 'Your first project', note: 'Pick a folder. Tollgate suggests its checks and rules.' },
    { icon: 'runs', label: 'Your first run', note: 'Give an agent a task, then approve the exact change.' },
];

const input = 'w-full rounded-lg border border-rule px-3 py-2 focus:border-sign';

function TextField({
    name,
    label,
    error,
    ...rest
}: {
    name: string;
    label: string;
    error?: string;
} & React.InputHTMLAttributes<HTMLInputElement>) {
    return (
        <div>
            <label htmlFor={name} className="mb-1 block text-sm font-medium">
                {label}
            </label>
            <input id={name} name={name} required className={input} {...rest} />
            {error && <p className="mt-1 text-sm text-stop">{error}</p>}
        </div>
    );
}

/** The first person's form, reached only by the link `tollgate:setup` prints. */
export default function Setup() {
    // The link's signature covers the form too, so it is sent back to the same address.
    const { url } = usePage();
    const [ownComputer, setOwnComputer] = useState(true);

    return (
        <>
            <Head title="Set up Tollgate" />
            <div className="grid min-h-screen bg-paper font-sans text-ink lg:grid-cols-2">
                <aside className="bg-sign px-6 py-8 text-white lg:flex lg:flex-col lg:justify-between lg:p-12">
                    <p className="flex items-center gap-2.5 text-lg font-semibold">
                        <svg viewBox="0 0 32 32" aria-hidden="true" className="size-8">
                            <rect width="32" height="32" rx="7" fill="#091540" />
                            <rect x="5" y="20" width="4" height="8" fill="#fff" />
                            <rect x="7" y="15" width="22" height="5" rx="1" fill="#F2B705" />
                        </svg>
                        Tollgate
                    </p>
                    <div className="mt-6 lg:mt-0">
                        <h1 className="max-w-md text-2xl leading-tight font-semibold lg:text-4xl">
                            Set up Tollgate for yourself
                        </h1>
                        <ol className="mt-8 hidden space-y-6 lg:block">
                            {steps.map((step, index) => (
                                <li key={step.label} className="relative flex items-start gap-4">
                                    {index < steps.length - 1 && (
                                        <span
                                            aria-hidden="true"
                                            className="absolute top-10 -bottom-6 left-5 w-0.5 -translate-x-1/2 bg-white/25"
                                        />
                                    )}
                                    <span
                                        className={`flex size-10 shrink-0 items-center justify-center rounded-full ${index === 0 ? 'bg-amber text-ink' : 'bg-white/15'}`}
                                    >
                                        <Icon name={step.icon} className="size-5" />
                                    </span>
                                    <span>
                                        <span className="block font-medium">{step.label}</span>
                                        <span className="block text-sm text-white/75">{step.note}</span>
                                    </span>
                                </li>
                            ))}
                        </ol>
                    </div>
                    <p className="mt-6 hidden text-sm text-white/70 lg:block">
                        Your account stays in this Tollgate. It is sent nowhere else.
                    </p>
                </aside>
                <main className="flex items-center justify-center px-6 py-8 lg:py-12">
                    <Form
                        action={url}
                        method="post"
                        disableWhileProcessing
                        className="w-full max-w-md space-y-4 rounded-xl border border-rule bg-white p-6 shadow-sm"
                    >
                        {({ errors, processing }) => (
                            <>
                                <h2 className="text-xl font-semibold">Your account</h2>
                                <TextField name="name" label="Your name" autoComplete="name" error={errors.name} />
                                <TextField
                                    name="email"
                                    label="Email"
                                    type="email"
                                    autoComplete="username"
                                    error={errors.email}
                                />
                                <div className="grid gap-4 sm:grid-cols-2">
                                    <TextField
                                        name="password"
                                        label="Password"
                                        type="password"
                                        autoComplete="new-password"
                                        minLength={8}
                                        error={errors.password}
                                    />
                                    <TextField
                                        name="password_confirmation"
                                        label="The same again"
                                        type="password"
                                        autoComplete="new-password"
                                        minLength={8}
                                    />
                                </div>
                                <TextField
                                    name="organization"
                                    label="A name for your projects"
                                    defaultValue="My projects"
                                    maxLength={100}
                                    error={errors.organization}
                                />
                                <div className="flex items-start gap-3 rounded-lg border border-rule bg-paper/60 p-4">
                                    <Logo service="claude" name="Claude Code" size="size-8" />
                                    <Switch
                                        checked={ownComputer}
                                        onChange={setOwnComputer}
                                        label="Let me use my own Claude plan"
                                        description="Your own Claude Code does the work, on this computer and outside Tollgate's sandbox. You can change this in the rules."
                                    />
                                </div>
                                <input type="hidden" name="own_computer" value={ownComputer ? '1' : '0'} />
                                <button
                                    type="submit"
                                    disabled={processing}
                                    className="flex w-full items-center justify-center gap-2 rounded-lg bg-sign px-4 py-2.5 font-medium text-white shadow-sm hover:bg-sign-deep disabled:opacity-60"
                                >
                                    {processing ? 'Setting up…' : 'Set up Tollgate'}
                                    <Icon name="arrow" className="size-4" />
                                </button>
                                <p className="text-xs text-muted">
                                    While you are the only person here, you approve your own rule changes, and each one
                                    is marked as self-approved.
                                </p>
                            </>
                        )}
                    </Form>
                </main>
            </div>
        </>
    );
}
