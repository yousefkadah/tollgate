import { Link } from '@inertiajs/react';

import { Icon, type IconName } from './icons';
import { Logo } from './logos';
import type { Provider } from '../types';

/** One step of the loop Tollgate can run by itself, and whether it does in some project. */
interface LoopStep {
    icon: IconName;
    label: string;
    note: string;
    /** `self`: Tollgate does it by itself; `person`: a person does it; `always`: it always happens. */
    who: 'self' | 'person' | 'always';
}

/**
 * The loop from a marked ticket to an answered pull request, as the rules set it. With `ownComputer`,
 * marked tickets wait for a person to open Claude Code.
 */
export function LoopStrip({
    marked,
    retries,
    follows,
    ownComputer,
}: {
    marked: boolean;
    retries: boolean;
    follows: boolean;
    ownComputer: boolean;
}) {
    const steps: LoopStep[] = [
        {
            icon: 'ticket',
            label: 'Ticket marked',
            note: marked ? (ownComputer ? 'Prepared by itself' : 'Starts by itself') : 'A person starts it',
            who: marked ? 'self' : 'person',
        },
        ownComputer
            ? { icon: 'terminal', label: 'Agent works', note: 'You start Claude Code', who: 'person' }
            : { icon: 'build', label: 'Agent works', note: 'In a sandbox', who: 'always' },
        { icon: 'check', label: 'Checks run', note: 'On Tollgate’s own copy', who: 'always' },
        {
            icon: 'retry',
            label: 'Checks fail?',
            note: retries ? 'Tries again, told why' : 'The run stops',
            who: retries ? 'self' : 'person',
        },
        { icon: 'people', label: 'You approve', note: 'Always a person', who: 'person' },
        {
            icon: 'branch',
            label: 'Request answered?',
            note: follows ? 'Tries again, told how' : 'A person looks at it',
            who: follows ? 'self' : 'person',
        },
    ];
    const tone = {
        self: 'bg-sign text-white',
        person: 'bg-amber text-ink',
        always: 'bg-paper text-ink border border-rule',
    };
    return (
        <ol className="grid gap-2 sm:grid-cols-3 lg:grid-cols-6">
            {steps.map((step, index) => (
                <li
                    key={step.label}
                    className="relative flex items-center gap-3 rounded-xl border border-rule bg-white p-3 shadow-sm sm:flex-col sm:items-start"
                >
                    <span
                        className={`flex size-9 shrink-0 items-center justify-center rounded-full ${tone[step.who]}`}
                        aria-hidden="true"
                    >
                        <Icon name={step.icon} className="size-4.5" />
                    </span>
                    <span>
                        <span className="block text-sm font-medium">{step.label}</span>
                        <span className="block text-xs text-muted">{step.note}</span>
                    </span>
                    {index < steps.length - 1 && (
                        <span
                            className="absolute top-1/2 -right-2 z-10 hidden -translate-y-1/2 text-muted lg:block"
                            aria-hidden="true"
                        >
                            <Icon name="arrow" className="size-3.5" />
                        </span>
                    )}
                </li>
            ))}
        </ol>
    );
}

/** The key to the loop's colours. */
export function LoopKey() {
    return (
        <p className="mt-2 flex flex-wrap gap-4 text-xs text-muted">
            <span className="flex items-center gap-1.5">
                <span className="size-2.5 rounded-full bg-sign" aria-hidden="true" /> Tollgate does it by itself
            </span>
            <span className="flex items-center gap-1.5">
                <span className="size-2.5 rounded-full bg-amber" aria-hidden="true" /> A person does it
            </span>
        </p>
    );
}

/** Whether something Tollgate may do by itself is on, with how to turn it on. */
export function SwitchTile({
    icon,
    label,
    on,
    detail,
    turnOn,
}: {
    icon: IconName;
    label: string;
    on: boolean;
    detail: string;
    /** Where to turn it on in the rules, if this person may. */
    turnOn: string | null;
}) {
    return (
        <div className={`rounded-xl border p-4 ${on ? 'border-sign/40 bg-sign/5' : 'border-rule bg-white'}`}>
            <div className="flex items-center justify-between gap-3">
                <span className="flex items-center gap-2 font-medium">
                    <Icon name={icon} className="size-4.5" />
                    {label}
                </span>
                <span
                    className={`rounded-full px-2.5 py-0.5 text-xs font-semibold ${on ? 'bg-sign text-white' : 'bg-paper text-muted'}`}
                >
                    {on ? 'On' : 'Off'}
                </span>
            </div>
            <p className="mt-2 text-sm text-muted">{detail}</p>
            {!on && turnOn && (
                <Link
                    href={turnOn}
                    className="mt-3 inline-flex items-center gap-1.5 text-sm font-medium text-sign hover:underline"
                >
                    Turn it on in the rules
                    <Icon name="arrow" className="size-3.5" />
                </Link>
            )}
        </div>
    );
}

export const trackerNames: Partial<Record<Provider, string>> = {
    github: 'GitHub',
    gitlab: 'GitLab',
    jira: 'Jira',
    linear: 'Linear',
};

export const placeHints: Partial<Record<Provider, string>> = {
    github: 'owner/repo',
    gitlab: 'group/project',
    jira: 'Project key, such as ENG',
    linear: 'Team key, such as ENG',
};

/** A tracker's logo and name. */
export function Tracker({ provider }: { provider: Provider }) {
    const name = trackerNames[provider] ?? provider;
    return (
        <span className="inline-flex items-center gap-1.5">
            <Logo service={provider} name={name} bare size="size-4" />
            {name}
        </span>
    );
}
