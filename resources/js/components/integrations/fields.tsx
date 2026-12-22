import type { InputHTMLAttributes, ReactNode } from 'react';

const inputClass = 'w-full rounded-lg border border-rule bg-white px-3 py-2.5 focus:border-sign';

export function Field({
    name,
    label,
    hint,
    error,
    ...input
}: { name: string; label: string; hint?: string; error?: string } & InputHTMLAttributes<HTMLInputElement>) {
    return (
        <div>
            <label className="mb-1 block text-sm font-medium" htmlFor={name}>
                {label}
            </label>
            <input
                id={name}
                name={name}
                aria-invalid={error ? true : undefined}
                aria-describedby={error ? `${name}-error` : undefined}
                className={inputClass}
                {...input}
            />
            {hint && <p className="mt-1 text-xs text-muted">{hint}</p>}
            {error && (
                <p id={`${name}-error`} className="mt-1 text-sm text-stop">
                    {error}
                </p>
            )}
        </div>
    );
}

export function Step({ number, title, children }: { number: number; title: string; children: ReactNode }) {
    return (
        <li className="flex gap-4">
            <span className="grid size-7 shrink-0 place-items-center rounded-full bg-sign text-xs font-semibold text-white">
                {number}
            </span>
            <div className="min-w-0 flex-1 space-y-3 pb-1">
                <h3 className="pt-0.5 font-medium">{title}</h3>
                {children}
            </div>
        </li>
    );
}
