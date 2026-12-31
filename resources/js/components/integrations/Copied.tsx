import { useState } from 'react';

import { copyText } from '../copy';

/** One line of a list, with a button that copies it. */
export function Copied({ label, value }: { label: string; value: string }) {
    const [copied, setCopied] = useState(false);
    const copy = async () => {
        setCopied(await copyText(value));
        setTimeout(() => setCopied(false), 2000);
    };
    return (
        <li className="flex items-center gap-3 px-3 py-2">
            <span className="min-w-0 flex-1">
                <span className="block text-xs text-muted">{label}</span>
                <span className="block font-mono text-sm break-all">{value}</span>
            </span>
            <button
                type="button"
                onClick={() => void copy()}
                className="shrink-0 rounded-md border border-rule px-2.5 py-1 text-xs hover:bg-paper"
            >
                {copied ? 'Copied' : 'Copy'}
                <span className="sr-only"> {label}</span>
            </button>
        </li>
    );
}
