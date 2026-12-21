import { useEffect, useRef } from 'react';

import { Icon } from '../icons';
import { dropDraft } from './store';

/** Says that the setup helper filled this form in, and what is left for the person. */
export default function DraftNote({ next }: { next: string }) {
    const note = useRef<HTMLDivElement>(null);
    useEffect(() => {
        note.current?.scrollIntoView({ block: 'start' });
    }, []);
    return (
        <div
            ref={note}
            role="status"
            className="mb-5 flex scroll-mt-6 flex-wrap items-center gap-x-4 gap-y-2 rounded-xl border border-live bg-tint/70 px-4 py-3 text-sm"
        >
            <span className="flex min-w-0 flex-1 basis-64 items-start gap-2.5">
                <Icon name="helper" className="mt-0.5 size-4 text-sign" />
                <span>
                    <span className="font-medium">Filled in by the setup helper.</span> {next}
                </span>
            </span>
            <button type="button" onClick={dropDraft} className="text-sign hover:underline">
                Clear it
            </button>
        </div>
    );
}
