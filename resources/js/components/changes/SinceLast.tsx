import type { DiffFile, Since } from './patch';
import { Text } from './Text';

const lines = (count: number) => `${count.toLocaleString()} line${count === 1 ? '' : 's'}`;

const parts = [
    { state: 'changed', bar: 'bg-amber', says: 'changed again' },
    { state: 'new', bar: 'bg-sign', says: 'not in it' },
    { state: 'same', bar: 'bg-rule', says: 'exactly the same' },
] as const;

/** What this attempt changes that the one before didn't, for someone who read that one. */
export default function SinceLast({
    number,
    files,
    dropped,
    only,
    setOnly,
}: {
    number: number;
    files: DiffFile[];
    dropped: string[];
    only: boolean;
    setOnly: (only: boolean) => void;
}) {
    const count = (state: Since['state']) => files.filter((file) => file.since?.state === state).length;
    const same = count('same');
    return (
        <section
            aria-labelledby="since-title"
            className="mb-4 rounded-xl border border-amber/60 bg-white p-4 text-sm shadow-sm"
        >
            <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
                <h3 id="since-title" className="font-medium">
                    {same === files.length && dropped.length === 0
                        ? `The same change as attempt ${number}`
                        : `Compared with attempt ${number}`}
                </h3>
                {same > 0 && same < files.length && (
                    <button
                        type="button"
                        aria-pressed={only}
                        onClick={() => setOnly(!only)}
                        className="ml-auto min-h-9 rounded-lg border border-rule bg-white px-3 text-sm hover:bg-tint"
                    >
                        {only ? 'Show every file' : 'Show only what’s new'}
                    </button>
                )}
            </div>
            <div className="mt-3 flex h-2 gap-0.5 overflow-hidden rounded-full" aria-hidden="true">
                {parts.map(
                    ({ state, bar }) =>
                        count(state) > 0 && <span key={state} className={bar} style={{ flexGrow: count(state) }} />,
                )}
            </div>
            <ul className="mt-2 flex flex-wrap gap-x-5 gap-y-1 text-muted">
                {parts.map(
                    ({ state, bar, says }) =>
                        count(state) > 0 && (
                            <li key={state} className="flex items-center gap-2">
                                <span className={`size-2.5 rounded-full ${bar}`} aria-hidden="true" />
                                {count(state)} file{count(state) === 1 ? '' : 's'} {says}
                            </li>
                        ),
                )}
            </ul>
            {count('changed') > 0 && (
                <p className="mt-2 flex items-center gap-2 text-muted">
                    <span className="h-4 w-1 shrink-0 bg-amber" aria-hidden="true" />A bar like this, at the right of a
                    line, marks what attempt {number} didn’t have.
                </p>
            )}
            {dropped.length > 0 && (
                <p className="mt-2 [overflow-wrap:anywhere] text-muted">
                    No longer changed:{' '}
                    <span className="font-mono text-xs text-ink">
                        <Text text={dropped.join(', ')} />
                    </span>
                </p>
            )}
        </section>
    );
}

/** One file's place in that comparison. */
export function SinceBadge({ since, number }: { since: Since | undefined; number: number }) {
    if (!since) return null;
    const { state, fresh, gone } = since;
    if (state === 'same') return <span className="shrink-0 text-xs text-muted">Same as attempt {number}</span>;
    const says =
        state === 'new'
            ? `Not in attempt ${number}`
            : [fresh > 0 && `${lines(fresh)} new`, gone > 0 && `${lines(gone)} gone`].filter(Boolean).join(', ') ||
              `Changed since attempt ${number}`;
    return <span className="shrink-0 rounded-full bg-amber/20 px-2 py-0.5 text-xs font-medium text-ink">{says}</span>;
}
