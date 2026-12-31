import { Form } from '@inertiajs/react';

import CommandBox from '../CommandBox';
import { Icon, type IconName } from '../icons';
import { Doors } from './RoleCards';
import { type May, type Role, aRole } from './roles';

export interface NewCode {
    id: number;
    email: string;
    /** A member who gets another role, rather than someone new. */
    member: string | null;
    /** Whether `member` signed in with a company account and gets a first role. */
    arrived: boolean;
    code: string;
}

/** The role a second person agreed to for whoever reads the page. */
export interface YourRole {
    id: number;
    role: Role;
    agreed_by: string | null;
    until: string;
}

/** Whoever asked has the link and whoever agreed has the code, so neither can come in as the person. */
export function Halves({ you, person }: { you: 'link' | 'code'; person: string }) {
    const halves: { key: 'link' | 'code'; icon: IconName; title: string; mine: string; theirs: string }[] = [
        { key: 'link', icon: 'chain', title: 'The link', mine: 'You send it', theirs: 'Whoever is in charge sends it' },
        { key: 'code', icon: 'key', title: 'The code', mine: 'You tell it', theirs: 'Whoever agreed tells it' },
    ];
    return (
        <div className="flex flex-col items-stretch gap-2 sm:flex-row sm:items-center" aria-label="Who has what">
            {halves.map((half) => (
                <div key={half.key} className="contents">
                    <div
                        className={`flex flex-1 items-center gap-3 rounded-xl border p-3 ${
                            half.key === you ? 'border-amber bg-amber/10' : 'border-rule bg-white'
                        }`}
                    >
                        <span
                            className={`flex size-9 shrink-0 items-center justify-center rounded-full ${
                                half.key === you ? 'bg-amber text-ink' : 'bg-tint text-sign'
                            }`}
                        >
                            <Icon name={half.icon} />
                        </span>
                        <span className="min-w-0 text-sm">
                            <span className="block font-medium">{half.title}</span>
                            <span className="block text-xs text-muted">
                                {half.key === you ? half.mine : half.theirs}
                            </span>
                        </span>
                    </div>
                    <Icon
                        name={half.key === 'link' ? 'plus' : 'arrow'}
                        className={`mx-auto size-4 shrink-0 text-muted ${half.key === 'code' ? 'rotate-90 sm:rotate-0' : ''}`}
                    />
                </div>
            ))}
            <div className="flex flex-1 items-center gap-3 rounded-xl border border-rule bg-white p-3">
                <span className="flex size-9 shrink-0 items-center justify-center rounded-full bg-sign text-white">
                    <Icon name="connected" />
                </span>
                <span className="min-w-0 text-sm">
                    <span className="block font-medium [overflow-wrap:anywhere]">{person}</span>
                    <span className="block text-xs text-muted">Only they get both</span>
                </span>
            </div>
        </div>
    );
}

/** The code of whoever agreed, on the one page that shows it. */
export function CodeCard({ code }: { code: NewCode }) {
    const who = code.member ?? code.email;
    return (
        <section
            aria-label="The code to tell"
            className="mb-8 rounded-2xl border-2 border-amber bg-white p-5 shadow-sm"
        >
            <div className="mb-4 flex items-start gap-3">
                <span className="flex size-10 shrink-0 items-center justify-center rounded-full bg-amber text-ink">
                    <Icon name="key" className="size-5" />
                </span>
                <div className="min-w-0">
                    <h2 className="font-semibold [overflow-wrap:anywhere]">Tell {who} this code yourself</h2>
                    <p className="text-sm text-muted">
                        It is shown only now. Call or meet them, and don&apos;t pass it on through whoever asked: that
                        you reached them shows they are who they should be.{' '}
                        {code.arrived
                            ? 'They enter it on the page where they wait, and are in.'
                            : code.member && 'They enter it on this page, and have the new role from then on.'}
                    </p>
                </div>
            </div>
            <CommandBox command={code.code} />
            {!code.member && (
                <div className="mt-4">
                    <Halves you="code" person={code.email} />
                </div>
            )}
        </section>
    );
}

/** Where a member takes the role somebody agreed to, with the code that person told them. */
export function YourNewRole({ offered, may }: { offered: YourRole; may: May }) {
    const from = offered.agreed_by ?? 'Whoever approves rules';
    return (
        <section
            aria-label="Your new role"
            className="mb-5 rounded-2xl border-2 border-amber bg-white p-5 shadow-sm sm:max-w-2xl"
        >
            <div className="mb-4 flex items-start gap-3">
                <span className="flex size-10 shrink-0 items-center justify-center rounded-full bg-amber text-ink">
                    <Icon name="key" className="size-5" />
                </span>
                <div className="min-w-0">
                    <h3 className="font-semibold">You can become {aRole(offered.role)}</h3>
                    <p className="text-sm text-muted">
                        {from} agreed to it and has a code for you. Ask them for it and enter it here.
                    </p>
                </div>
            </div>
            <Doors may={may} />
            <Form
                action={`/invitations/${offered.id}/acceptance`}
                method="post"
                className="mt-4 border-t border-rule pt-4"
            >
                {({ errors, processing }) => (
                    <>
                        <label htmlFor={`code-${offered.id}`} className="mb-1 block text-sm font-medium">
                            Their code
                        </label>
                        <div className="flex flex-wrap gap-2">
                            <input
                                id={`code-${offered.id}`}
                                name="code"
                                required
                                autoComplete="off"
                                autoCapitalize="none"
                                spellCheck={false}
                                placeholder="xxxxx-xxxxx"
                                className="w-44 rounded-lg border border-rule px-3 py-2 font-mono focus:border-sign"
                            />
                            <button
                                type="submit"
                                disabled={processing}
                                className="flex min-h-10 items-center gap-2 rounded-lg bg-sign px-5 text-sm font-medium text-white shadow-sm hover:bg-sign-deep disabled:opacity-60"
                            >
                                <Icon name="check" />
                                Take the role
                            </button>
                        </div>
                        {errors.code && <p className="mt-2 text-sm text-stop">{errors.code}</p>}
                    </>
                )}
            </Form>
        </section>
    );
}
