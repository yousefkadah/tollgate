import { useState, type KeyboardEvent, type ReactNode } from 'react';

import { Icon, type IconName } from '../icons';

/** Why a path can't be a rule pattern, or null when it can. The server checks again. */
export function pathProblem(path: string): string | null {
    if (path.startsWith('/')) return 'Paths start at the repository root, without a leading /.';
    if (path.includes('\\')) return 'Use / between folders.';
    const segments = path.replace(/\/$/, '').split('/');
    if (segments.some((segment) => segment === '.' || segment === '..')) return 'A path can’t contain . or .. folders.';
    if (segments.some((segment) => segment === '')) return 'A path can’t contain an empty folder (//).';
    return null;
}

/** A card holding one part of the rules. */
export function EditorSection({
    id,
    icon,
    title,
    description,
    children,
}: {
    id: string;
    icon: IconName;
    title: string;
    description: string;
    children: ReactNode;
}) {
    return (
        <section id={id} aria-labelledby={`${id}-title`} className="scroll-mt-6 rounded-xl border border-rule bg-white">
            <header className="flex items-start gap-3 border-b border-rule px-5 py-4">
                <span className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-tint text-sign">
                    <Icon name={icon} className="size-5" />
                </span>
                <div>
                    <h2 id={`${id}-title`} className="font-semibold">
                        {title}
                    </h2>
                    <p className="mt-0.5 text-sm text-muted">{description}</p>
                </div>
            </header>
            <div className="divide-y divide-rule/60 px-5">{children}</div>
        </section>
    );
}

/** One setting: its name and what it means on the left, the control on the right. */
export function Field({
    label,
    htmlFor,
    hint,
    children,
}: {
    label: string;
    htmlFor?: string;
    hint?: ReactNode;
    children: ReactNode;
}) {
    return (
        <div className="grid gap-3 py-4 md:grid-cols-[14rem_1fr] md:gap-6">
            <div>
                {htmlFor ? (
                    <label htmlFor={htmlFor} className="text-sm font-medium">
                        {label}
                    </label>
                ) : (
                    <p className="text-sm font-medium">{label}</p>
                )}
                {hint && <p className="mt-1 text-xs leading-5 text-muted">{hint}</p>}
            </div>
            <div className="min-w-0">{children}</div>
        </div>
    );
}

/** A list of path patterns, typed one at a time and shown as chips. */
export function PathList({
    id,
    value,
    onChange,
    placeholder = 'Type a path and press Enter',
    suggestions = [],
    label,
    validate = pathProblem,
}: {
    id?: string;
    value: string[];
    onChange: (paths: string[]) => void;
    placeholder?: string;
    suggestions?: string[];
    label?: string;
    /** Why an entry can't be added, or null when it can. Path patterns by default. */
    validate?: (entry: string) => string | null;
}) {
    const [draft, setDraft] = useState('');
    const [problem, setProblem] = useState<string | null>(null);

    const add = (raw: string) => {
        const path = raw.trim();
        if (!path) return;
        const issue = validate(path);
        if (issue) {
            setProblem(issue);
            return;
        }
        if (!value.includes(path)) onChange([...value, path]);
        setDraft('');
        setProblem(null);
    };

    const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
        if (event.key === 'Enter' || event.key === ',') {
            event.preventDefault();
            add(draft);
        } else if (event.key === 'Backspace' && draft === '' && value.length > 0) {
            onChange(value.slice(0, -1));
        }
    };

    const offered = suggestions.filter((suggestion) => !value.includes(suggestion));

    return (
        <div>
            <div
                className={`flex flex-wrap items-center gap-1.5 rounded-lg border bg-white px-2 py-1.5 focus-within:outline-3 focus-within:outline-offset-2 focus-within:outline-amber ${problem ? 'border-stop' : 'border-rule'}`}
            >
                {value.map((path) => (
                    <span
                        key={path}
                        className="inline-flex items-center gap-0.5 rounded-md bg-paper py-0.5 pr-0.5 pl-2 font-mono text-xs text-ink ring-1 ring-rule"
                    >
                        {path}
                        <button
                            type="button"
                            aria-label={`Remove ${path}`}
                            onClick={() => onChange(value.filter((other) => other !== path))}
                            className="rounded px-1.5 text-sm leading-5 text-muted hover:bg-rule/60 hover:text-ink"
                        >
                            ×
                        </button>
                    </span>
                ))}
                <input
                    id={id}
                    aria-label={label}
                    value={draft}
                    onChange={(event) => {
                        setDraft(event.target.value);
                        setProblem(null);
                    }}
                    onKeyDown={onKeyDown}
                    onBlur={() => add(draft)}
                    placeholder={value.length > 0 ? 'Add another' : placeholder}
                    spellCheck={false}
                    autoCapitalize="off"
                    autoCorrect="off"
                    style={{ outline: 'none' }}
                    className="min-w-[9rem] flex-1 bg-transparent px-1 py-1 font-mono text-sm placeholder:font-sans placeholder:text-muted/70"
                />
            </div>
            {problem && <p className="mt-1 text-xs text-stop">{problem}</p>}
            {offered.length > 0 && (
                <div className="mt-2 flex flex-wrap items-center gap-1.5">
                    <span className="text-xs text-muted">Add</span>
                    {offered.map((suggestion) => (
                        <button
                            key={suggestion}
                            type="button"
                            onClick={() => onChange([...value, suggestion])}
                            className="rounded-md border border-dashed border-rule px-2 py-0.5 font-mono text-xs text-muted hover:border-sign hover:text-sign"
                        >
                            + {suggestion}
                        </button>
                    ))}
                </div>
            )}
        </div>
    );
}

/** One choice among a few, shown side by side. */
export function Segmented<T extends string>({
    label,
    value,
    options,
    onChange,
}: {
    label: string;
    value: T;
    options: { value: T; label: string }[];
    onChange: (value: T) => void;
}) {
    return (
        <div
            role="radiogroup"
            aria-label={label}
            className="inline-flex flex-wrap gap-1 rounded-lg bg-paper p-1 ring-1 ring-rule"
        >
            {options.map((option) => {
                const selected = option.value === value;
                return (
                    <button
                        key={option.value}
                        type="button"
                        role="radio"
                        aria-checked={selected}
                        onClick={() => onChange(option.value)}
                        className={`rounded-md px-3 py-1.5 text-sm transition-colors ${selected ? 'bg-white font-medium text-ink shadow-sm ring-1 ring-rule' : 'text-muted hover:text-ink'}`}
                    >
                        {option.label}
                    </button>
                );
            })}
        </div>
    );
}

/** Any number of choices, each a pill that is on or off. */
export function PillGroup({
    label,
    value,
    options,
    onChange,
}: {
    label: string;
    value: string[];
    options: { value: string; label: string }[];
    onChange: (value: string[]) => void;
}) {
    const unknown = value
        .filter((chosen) => !options.some((option) => option.value === chosen))
        .map((chosen) => ({ value: chosen, label: chosen }));
    return (
        <div role="group" aria-label={label} className="flex flex-wrap gap-2">
            {[...options, ...unknown].map((option) => {
                const on = value.includes(option.value);
                return (
                    <button
                        key={option.value}
                        type="button"
                        aria-pressed={on}
                        onClick={() =>
                            onChange(on ? value.filter((other) => other !== option.value) : [...value, option.value])
                        }
                        className={`inline-flex items-center gap-1.5 rounded-full border px-3 py-1 text-sm transition-colors ${on ? 'border-sign bg-sign text-white' : 'border-rule bg-white text-ink hover:border-sign/60'}`}
                    >
                        <span aria-hidden className={on ? '' : 'text-muted'}>
                            {on ? '✓' : '+'}
                        </span>
                        {option.label}
                    </button>
                );
            })}
        </div>
    );
}

/** A setting that is on or off. */
export function Switch({
    checked,
    onChange,
    label,
    description,
}: {
    checked: boolean;
    onChange: (checked: boolean) => void;
    label: string;
    description?: string;
}) {
    return (
        <button
            type="button"
            role="switch"
            aria-checked={checked}
            onClick={() => onChange(!checked)}
            className="flex items-start gap-3 text-left"
        >
            <span
                aria-hidden
                className={`relative mt-0.5 inline-flex h-5 w-9 shrink-0 rounded-full transition-colors ${checked ? 'bg-sign' : 'bg-rule'}`}
            >
                <span
                    className={`absolute top-0.5 left-0.5 h-4 w-4 rounded-full bg-white shadow transition-transform ${checked ? 'translate-x-4' : ''}`}
                />
            </span>
            <span>
                <span className="block text-sm font-medium">{label}</span>
                {description && <span className="mt-0.5 block text-sm text-muted">{description}</span>}
            </span>
        </button>
    );
}

/** A whole number with buttons to step it. */
export function Stepper({
    label,
    value,
    onChange,
    min = 0,
    max = 100000,
    unit,
}: {
    label: string;
    value: number;
    onChange: (value: number) => void;
    min?: number;
    max?: number;
    unit?: string;
}) {
    const set = (next: number) => onChange(Math.min(max, Math.max(min, next)));
    return (
        <span className="inline-flex items-center gap-2">
            <span className="inline-flex items-center overflow-hidden rounded-lg border border-rule bg-white">
                <button
                    type="button"
                    aria-label={`Lower ${label}`}
                    disabled={value <= min}
                    onClick={() => set(value - 1)}
                    className="px-3 py-1.5 text-muted hover:bg-paper hover:text-ink disabled:opacity-40"
                >
                    −
                </button>
                <input
                    type="number"
                    inputMode="numeric"
                    aria-label={label}
                    min={min}
                    max={max}
                    value={value}
                    onChange={(event) => {
                        const next = Number.parseInt(event.target.value, 10);
                        if (!Number.isNaN(next)) set(next);
                    }}
                    className="w-16 [appearance:textfield] border-x border-rule py-1.5 text-center text-sm tabular-nums [&::-webkit-inner-spin-button]:appearance-none [&::-webkit-outer-spin-button]:appearance-none"
                />
                <button
                    type="button"
                    aria-label={`Raise ${label}`}
                    disabled={value >= max}
                    onClick={() => set(value + 1)}
                    className="px-3 py-1.5 text-muted hover:bg-paper hover:text-ink disabled:opacity-40"
                >
                    +
                </button>
            </span>
            {unit && <span className="text-sm text-muted">{unit}</span>}
        </span>
    );
}

export const inputClass =
    'w-full rounded-lg border border-rule bg-white px-3 py-1.5 text-sm placeholder:text-muted/70 disabled:bg-paper';

export const selectClass = 'rounded-lg border border-rule bg-white px-3 py-1.5 text-sm';
