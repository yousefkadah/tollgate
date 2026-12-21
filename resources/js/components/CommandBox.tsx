import { useState } from 'react';

import { Icon } from './icons';

/** A command to paste in a terminal, with a button that copies it. */
export default function CommandBox({ command }: { command: string }) {
    const [copied, setCopied] = useState(false);
    const copy = async () => {
        await navigator.clipboard?.writeText(command);
        setCopied(true);
    };
    return (
        <div className="flex flex-col items-stretch overflow-hidden rounded-lg border border-rule bg-ink sm:flex-row">
            <code className="min-w-0 flex-1 px-4 py-3 font-mono text-sm break-words whitespace-pre-wrap text-white">
                {command}
            </code>
            <button
                type="button"
                onClick={copy}
                className="flex shrink-0 items-center justify-center gap-1.5 bg-sign px-4 py-2 text-sm font-medium text-white hover:bg-sign-deep"
            >
                <Icon name={copied ? 'check' : 'copy'} className="size-4" />
                {copied ? 'Copied' : 'Copy'}
            </button>
        </div>
    );
}
