import CommandBox from '../CommandBox';
import { Icon } from '../icons';
import { ago } from '../progress';

export interface BackupsState {
    /** Whether one is made by itself every day. */
    daily: boolean;
    /** Whether they stopped being made. */
    late: boolean;
    keep: number;
    /** The newest first. */
    kept: { name: string; made_at: string; bytes: number }[];
    /** What makes one now. */
    command: string;
}

const DAYS = 14;

const size = (bytes: number) =>
    bytes < 1_000_000 ? `${Math.max(1, Math.round(bytes / 1000))} kB` : `${(bytes / 1_000_000).toFixed(1)} MB`;

const dayOf = (at: Date) => at.toDateString();

/** The last two weeks, oldest first, each with whether a backup was made that day. */
function days(kept: BackupsState['kept']): { day: Date; made: boolean }[] {
    const made = new Set(kept.map((backup) => dayOf(new Date(backup.made_at))));
    return Array.from({ length: DAYS }, (_, index) => {
        const day = new Date();
        day.setDate(day.getDate() - (DAYS - 1 - index));
        return { day, made: made.has(dayOf(day)) };
    });
}

/** Whether this Tollgate could be put back, at a glance. */
export function Backups({ backups }: { backups: BackupsState }) {
    const { daily, late, keep, kept, command } = backups;
    const newest = kept[0];
    const strip = days(kept);
    const state = late
        ? { says: 'They have stopped', tone: 'bg-stop/10 text-stop', icon: 'warning' as const }
        : daily
          ? { says: 'Made every day', tone: 'bg-good/40 text-ink', icon: 'check' as const }
          : { says: 'Only when you make one', tone: 'bg-amber/20 text-ink', icon: 'clock' as const };
    return (
        <section className="mt-10" aria-labelledby="backups">
            <h2 id="backups" className="mb-3 flex flex-wrap items-center gap-2 text-lg font-semibold">
                Backups
                <span
                    className={`flex items-center gap-1 rounded-full px-2.5 py-0.5 text-xs font-normal ${state.tone}`}
                >
                    <Icon name={state.icon} className="size-3.5" /> {state.says}
                </span>
            </h2>
            <div className="grid gap-5 rounded-xl border border-rule bg-white p-4 shadow-sm sm:p-5 lg:grid-cols-2">
                <div className="min-w-0">
                    <p className="text-sm">
                        {newest ? (
                            <>
                                The newest was made <strong className="font-semibold">{ago(newest.made_at)}</strong> and
                                is {size(newest.bytes)}.
                            </>
                        ) : (
                            'There is no backup yet.'
                        )}
                    </p>
                    <ol
                        className="mt-3 grid grid-cols-14 gap-1"
                        aria-label={`${strip.filter(({ made }) => made).length} of the last ${DAYS} days have a backup`}
                    >
                        {strip.map(({ day, made }) => (
                            <li
                                key={dayOf(day)}
                                title={`${day.toLocaleDateString('en-GB', { weekday: 'short', day: 'numeric', month: 'short' })}: ${made ? 'backed up' : 'none'}`}
                                className={`h-8 rounded ${made ? 'bg-sign' : 'border border-dashed border-rule bg-paper'}`}
                            />
                        ))}
                    </ol>
                    <p className="mt-1 flex justify-between text-[11px] text-muted" aria-hidden="true">
                        <span>two weeks ago</span>
                        <span>today</span>
                    </p>
                    <p className="mt-3 text-xs text-muted">
                        One file holds everyone, every project, rule, run, journal and delivered change. The last {keep}{' '}
                        days stay. The keys in <code>.env</code> are never in it: keep <code>APP_KEY</code> somewhere
                        else.
                    </p>
                </div>
                <div className="min-w-0 space-y-3 text-sm">
                    <div>
                        <p className="mb-1.5 font-medium">Make one now</p>
                        <CommandBox command={command} />
                    </div>
                    {!daily && (
                        <div>
                            <p className="mb-1.5 font-medium">
                                Make one every day: put this in <code>.env</code> and start Tollgate again
                            </p>
                            <CommandBox command="TOLLGATE_BACKUP_DIR=storage/backups" />
                        </div>
                    )}
                    {late && (
                        <p className="rounded-lg bg-stop/10 p-3 text-stop">
                            The newest is more than two days old. Make one now: it says what is in the way.
                        </p>
                    )}
                    <p className="text-xs text-muted">
                        Copy them to another computer, in case this one is lost. <code>tollgate:restore</code> puts one
                        back into an empty Tollgate, which waits until you let it go on.
                    </p>
                </div>
            </div>
        </section>
    );
}
