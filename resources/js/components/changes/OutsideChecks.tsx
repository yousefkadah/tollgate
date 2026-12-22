import type { OutsideCheck, OutsideChecks as Outside } from '../../types';
import { Icon, type IconName } from '../icons';
import { Text } from './Text';

type State = OutsideCheck['state'] | 'missing';

const states: Record<State, { says: string; icon: IconName; look: string; bar: string }> = {
    failed: { says: 'Failed', icon: 'stop', look: 'border-stop/40 bg-stop/5 text-stop', bar: 'bg-stop' },
    running: { says: 'Running', icon: 'clock', look: 'border-live/40 bg-live/10 text-ink', bar: 'bg-live' },
    missing: { says: 'Not reported yet', icon: 'clock', look: 'border-dashed border-rule text-muted', bar: 'bg-rule' },
    no_result: { says: 'No result', icon: 'waiting', look: 'border-rule bg-paper text-muted', bar: 'bg-rule' },
    passed: { says: 'Passed', icon: 'check', look: 'border-sign/30 bg-sign/5 text-sign', bar: 'bg-sign' },
};

const order: State[] = ['failed', 'running', 'missing', 'no_result', 'passed'];

const standings = {
    passed: { says: 'Nothing left to wait for', look: 'bg-sign text-white' },
    waiting: { says: 'Waiting for what must pass', look: 'bg-live/20 text-ink' },
    failed: { says: 'Something that must pass failed', look: 'bg-stop text-white' },
};

/** The checks other services ran on the delivered change: CI, scanners and code quality. */
export default function OutsideChecks({ outside, host }: { outside: Outside; host: string }) {
    const { checks, missing, standing, unread, followed } = outside;
    const all: { name: string; url: string | null; needed: boolean; state: State }[] = [
        ...checks,
        ...missing.map((name) => ({ name, url: null, needed: true, state: 'missing' as const })),
    ].sort((a, b) => order.indexOf(a.state) - order.indexOf(b.state) || Number(b.needed) - Number(a.needed));
    if (all.length === 0 && !unread) return null;
    const count = (state: State) => all.filter((check) => check.state === state).length;
    const shown = [...order].reverse().filter((state) => count(state) > 0);
    return (
        <section
            aria-labelledby="outside-title"
            className="mb-6 rounded-xl border border-rule bg-white p-4 shadow-sm sm:p-5"
        >
            <div className="flex flex-wrap items-center justify-between gap-2">
                <h2 id="outside-title" className="flex items-center gap-2 text-sm font-medium">
                    <Icon name="guard" className="size-4" />
                    Checks on {host}
                </h2>
                {standing && (
                    <span className={`rounded-full px-2.5 py-0.5 text-xs font-semibold ${standings[standing].look}`}>
                        {standings[standing].says}
                    </span>
                )}
            </div>
            {all.length > 0 && (
                <>
                    <div className="mt-3 flex h-2 gap-0.5 overflow-hidden rounded-full" aria-hidden="true">
                        {shown.map((state) => (
                            <span key={state} className={states[state].bar} style={{ flexGrow: count(state) }} />
                        ))}
                    </div>
                    <p className="mt-2 text-xs text-muted">
                        {shown.map((state) => `${count(state)} ${states[state].says.toLowerCase()}`).join(' · ')}
                    </p>
                    <ul className="mt-3 grid gap-2 sm:grid-cols-2">
                        {all.map((check, index) => (
                            <Check key={index} {...check} />
                        ))}
                    </ul>
                </>
            )}
            {unread && (
                <p className="mt-3 flex items-start gap-2 rounded-lg bg-amber/20 p-3 text-sm">
                    <Icon name="warning" className="mt-0.5 size-4 shrink-0" />
                    {unread}
                </p>
            )}
            {standing && (
                <p className="mt-3 text-xs text-muted">
                    Tollgate’s own check on {host} passes once the ones that must pass do
                    {followed && ' and the change this one follows is merged'}, so {host} only has to require that one.
                </p>
            )}
        </section>
    );
}

function Check({ name, url, needed, state }: { name: string; url: string | null; needed: boolean; state: State }) {
    const { says, icon, look } = states[state];
    return (
        <li className={`flex items-center gap-2 rounded-lg border px-3 py-2 text-sm ${look}`}>
            <Icon name={icon} className="size-4 shrink-0" />
            <span className="min-w-0 flex-1">
                <span className="block break-words text-ink">
                    {url ? (
                        <a href={url} target="_blank" rel="noreferrer" className="hover:underline">
                            <Text text={name} />
                        </a>
                    ) : (
                        <Text text={name} />
                    )}
                </span>
                <span className="text-xs">{says}</span>
            </span>
            {needed && (
                <span className="rounded-full border border-current px-2 py-0.5 text-xs font-medium">Must pass</span>
            )}
        </li>
    );
}
