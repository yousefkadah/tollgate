import { Icon } from '../icons';
import { count } from './story';
import type { Shortened as Made } from './types';

/** What a run made of the instruction file it was to shorten, above its change. */
export function Shortened({ made, read }: { made: Made; read: (() => void) | null }) {
    const { path, kept, before, after } = made;
    const most = Math.max(before ?? 0, after ?? 0, 1);
    const bars = [
        { title: 'Before', characters: before, look: 'bg-amber' },
        { title: 'Now', characters: after, look: made.over ? 'bg-amber' : 'bg-sign' },
    ];
    return (
        <section
            aria-labelledby="shortened"
            className="mb-8 rounded-xl border border-rule bg-white p-4 shadow-sm sm:p-5"
        >
            <h2 id="shortened" className="text-lg font-semibold break-words">
                {after === null
                    ? `There is no new ${path}`
                    : `${path} is ${made.over ? 'still too long' : 'short now'}`}
            </h2>
            <dl className="mt-3 max-w-2xl space-y-2 text-sm">
                {bars.map(
                    ({ title, characters, look }) =>
                        characters !== null && (
                            <div key={title} className="grid grid-cols-[3.5rem_1fr] items-center gap-x-3">
                                <dt className="text-muted">{title}</dt>
                                <dd>
                                    <span className="mb-0.5 block text-right tabular-nums">
                                        {count(characters, 'character')}
                                    </span>
                                    <span aria-hidden="true" className="block h-3 rounded bg-paper">
                                        <span
                                            className={`block h-full min-w-1 rounded ${look}`}
                                            style={{ width: `${(characters / most) * 100}%` }}
                                        />
                                    </span>
                                </dd>
                            </div>
                        ),
                )}
            </dl>
            <p
                className={`mt-4 flex max-w-3xl gap-2.5 text-sm ${made.kept_whole ? '' : 'rounded-lg bg-stop/10 p-3 ring-1 ring-stop/30'}`}
            >
                <Icon
                    name={made.kept_whole ? 'check' : 'warning'}
                    className={`mt-0.5 size-4 shrink-0 ${made.kept_whole ? 'text-sign' : 'text-stop'}`}
                />
                <span className="min-w-0 break-words">
                    {made.kept_whole
                        ? `Nothing is lost: the old text is in ${kept}, word for word. An agent looks there when a task needs it.`
                        : `The old text in ${kept} isn’t what it was. Look at what is missing before you approve.`}
                </span>
            </p>
            {read && after !== null && (
                <button
                    type="button"
                    onClick={read}
                    className="mt-4 flex min-h-10 items-center gap-2 rounded-lg border border-sign px-4 text-sm font-medium text-sign hover:bg-tint"
                >
                    <Icon name="edit" className="size-4" />
                    Read the new {path}
                </button>
            )}
        </section>
    );
}
