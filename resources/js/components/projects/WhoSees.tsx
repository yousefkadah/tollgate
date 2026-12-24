import { router } from '@inertiajs/react';
import { useState } from 'react';

import type { Project } from '../../types';
import { Icon } from '../icons';
import { PersonMark } from '../people/Person';
import { type Role, roleNames } from '../people/roles';
import { Switch } from '../rules/fields';

export interface Sees {
    /** Whether only some people see it. */
    limited: boolean;
    may_limit: boolean;
    people: {
        id: number;
        name: string;
        role: Role;
        /** Whether their role sees every project. */
        always: boolean;
        named: boolean;
    }[];
}

/** Who sees a project and its runs: everyone, or those whose role sees all of them and the people named here. */
export default function WhoSees({ project, sees }: { project: Project; sees: Sees }) {
    const [limited, setLimited] = useState(sees.limited);
    const [named, setNamed] = useState(() => sees.people.filter((one) => one.named).map((one) => one.id));
    const [saving, setSaving] = useState(false);
    const before = sees.people.filter((one) => one.named).map((one) => one.id);
    const changed =
        limited !== sees.limited ||
        (limited && (named.length !== before.length || named.some((id) => !before.includes(id))));
    const inside = sees.people.filter((one) => !limited || one.always || named.includes(one.id));
    const outside = sees.people.filter((one) => !inside.includes(one));
    const toggle = (id: number) => setNamed(named.includes(id) ? named.filter((one) => one !== id) : [...named, id]);
    const save = () =>
        router.put(
            `/projects/${project.id}/people`,
            { limited, people: named },
            { preserveScroll: true, onStart: () => setSaving(true), onFinish: () => setSaving(false) },
        );

    return (
        <section className="rounded-xl border border-rule bg-white p-5 shadow-sm">
            <h2 className="font-semibold">Who sees it</h2>
            <p className="mt-1 mb-4 text-sm text-muted">
                Whoever doesn&apos;t see this project sees none of its runs, changes or numbers either.
            </p>
            {sees.may_limit && (
                <Switch
                    checked={limited}
                    onChange={setLimited}
                    label="Only some people"
                    description="Chief engineers, rule approvers and auditors answer for every project, so they always see it."
                />
            )}
            <div className="mt-4 grid gap-3 sm:grid-cols-2">
                <Side title="See it" icon="folder" people={inside} />
                <Side title="Don't" icon="lock" people={outside} />
            </div>
            {limited && sees.may_limit && sees.people.some((one) => !one.always) && (
                <fieldset className="mt-4">
                    <legend className="mb-2 text-sm font-medium">Who else sees it</legend>
                    <ul className="divide-y divide-rule rounded-lg border border-rule">
                        {sees.people
                            .filter((one) => !one.always)
                            .map((one) => (
                                <li key={one.id}>
                                    <label className="flex cursor-pointer items-center gap-3 px-3 py-2.5 text-sm hover:bg-paper/60">
                                        <input
                                            type="checkbox"
                                            checked={named.includes(one.id)}
                                            onChange={() => toggle(one.id)}
                                            className="size-4 accent-sign"
                                        />
                                        <span className="min-w-0 flex-1 truncate font-medium">{one.name}</span>
                                        <span className="text-xs text-muted">{roleNames[one.role]}</span>
                                    </label>
                                </li>
                            ))}
                    </ul>
                </fieldset>
            )}
            {changed && (
                <button
                    type="button"
                    onClick={save}
                    disabled={saving}
                    className="mt-4 flex min-h-10 items-center gap-2 rounded-lg bg-sign px-5 text-sm font-medium text-white shadow-sm hover:bg-sign-deep disabled:opacity-60"
                >
                    <Icon name="check" />
                    Save
                </button>
            )}
        </section>
    );
}

function Side({ title, icon, people }: { title: string; icon: 'folder' | 'lock'; people: Sees['people'] }) {
    const shut = icon === 'lock';
    return (
        <div
            className={`rounded-lg border p-3 ${shut ? 'border-dashed border-rule bg-paper/50' : 'border-sign/30 bg-tint/40'}`}
        >
            <p className="mb-2 flex items-center gap-1.5 text-xs font-medium text-muted">
                <Icon name={icon} className="size-3.5" />
                {title}
            </p>
            {people.length === 0 ? (
                <p className="text-sm text-muted">Nobody</p>
            ) : (
                <ul className="flex flex-wrap gap-1.5">
                    {people.map((one) => (
                        <li
                            key={one.id}
                            className={`flex max-w-full items-center gap-1.5 rounded-full bg-white py-0.5 pr-2.5 pl-0.5 text-sm shadow-xs ${shut ? 'opacity-70' : ''}`}
                        >
                            <PersonMark id={one.id} name={one.name} size="small" />
                            <span className="truncate">{one.name}</span>
                        </li>
                    ))}
                </ul>
            )}
        </div>
    );
}
