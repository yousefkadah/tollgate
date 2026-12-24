import { Icon } from '../icons';
import { type May, type Role, abilities, roleNames, roleNotes, wayIn } from './roles';

/** The roles as cards, one of which is chosen. */
export function RolePicker({
    name,
    roles,
    value,
    onChange,
}: {
    name: string;
    roles: May[];
    value: Role;
    onChange: (role: Role) => void;
}) {
    return (
        <fieldset>
            <legend className="mb-2 text-sm font-medium">What they may do</legend>
            <div className="grid gap-2 sm:grid-cols-2 lg:grid-cols-5">
                {roles.map(({ role }) => (
                    <label
                        key={role}
                        className={`flex cursor-pointer flex-col rounded-xl border p-3 has-focus-visible:outline-3 has-focus-visible:outline-offset-2 has-focus-visible:outline-amber ${
                            value === role
                                ? 'border-sign bg-tint/60 ring-2 ring-sign/20'
                                : 'border-rule bg-white hover:border-sign'
                        }`}
                    >
                        <span className="flex items-center gap-2 text-sm font-medium">
                            <input
                                type="radio"
                                name={name}
                                value={role}
                                checked={value === role}
                                onChange={() => onChange(role)}
                                className="accent-sign"
                            />
                            {roleNames[role]}
                        </span>
                        <span className="mt-1 text-xs text-muted">{roleNotes[role]}</span>
                    </label>
                ))}
            </div>
        </fieldset>
    );
}

/** What a role may and may not do, as doors that are open or shut. */
export function Doors({ may, narrow = false }: { may: May; narrow?: boolean }) {
    return (
        <ul
            className={`grid grid-cols-2 gap-2 ${narrow ? '' : 'sm:grid-cols-4'}`}
            aria-label={`What ${roleNames[may.role]} may do`}
        >
            <li className="col-span-full flex items-center gap-2 rounded-lg border border-sign/30 bg-white px-2.5 py-2 text-xs">
                <span className="flex size-7 shrink-0 items-center justify-center rounded-md bg-sign text-white">
                    <Icon name="lessons" className="size-3.5" />
                </span>
                <span className="font-medium">See runs, changes and rules</span>
            </li>
            {abilities.map(({ key, icon, says }) => {
                const open = may[key];
                return (
                    <li
                        key={key}
                        className={`relative flex items-center gap-2 rounded-lg border px-2.5 py-2 text-xs transition-colors duration-300 ${
                            open
                                ? 'border-sign/30 bg-white text-ink'
                                : 'border-dashed border-rule bg-paper/60 text-muted'
                        }`}
                    >
                        <span
                            className={`flex size-7 shrink-0 items-center justify-center rounded-md transition-colors duration-300 ${
                                open ? 'bg-sign text-white' : 'bg-rule/50 text-muted'
                            }`}
                        >
                            <Icon name={open ? icon : 'lock'} className="size-3.5" />
                        </span>
                        <span className={open ? 'font-medium' : ''}>
                            {says}
                            <span className="sr-only">{open ? ': yes' : ': no'}</span>
                        </span>
                    </li>
                );
            })}
        </ul>
    );
}

/** How someone new comes in with `role`, and whose turn it is on the way. */
export function WayIn({ role, second }: { role: Role; second: boolean }) {
    const stops = wayIn(role, second);
    return (
        <ol className="grid gap-3 sm:grid-cols-4 sm:gap-0" aria-label="How they come in">
            {stops.map((stop, index) => (
                <li
                    key={stop.key}
                    className="relative flex items-start gap-3 sm:flex-col sm:items-center sm:gap-2 sm:px-2 sm:text-center"
                >
                    {index > 0 && (
                        <svg
                            aria-hidden="true"
                            viewBox="0 0 100 8"
                            preserveAspectRatio="none"
                            className="absolute top-4 right-[calc(50%+1.5rem)] hidden h-2 w-[calc(100%-3rem)] sm:block"
                        >
                            <path
                                d="M0 4 H100"
                                fill="none"
                                strokeWidth="2.5"
                                strokeDasharray="6 5"
                                strokeLinecap="round"
                                vectorEffect="non-scaling-stroke"
                                className={stop.skipped ? 'stroke-rule' : 'map-flow stroke-live'}
                            />
                        </svg>
                    )}
                    <span
                        className={`relative z-10 flex size-10 shrink-0 items-center justify-center rounded-full border-2 transition-colors duration-500 ${
                            stop.waits
                                ? 'border-amber bg-amber text-ink ring-4 ring-amber/30'
                                : stop.skipped
                                  ? 'border-dashed border-rule bg-white text-muted'
                                  : 'border-sign bg-tint text-sign'
                        }`}
                    >
                        <Icon name={stop.icon} className="size-4.5" />
                    </span>
                    <span className="min-w-0">
                        <span className={`block text-sm font-medium ${stop.skipped ? 'text-muted' : ''}`}>
                            {stop.title}
                        </span>
                        <span className="block text-xs text-muted">{stop.says}</span>
                    </span>
                </li>
            ))}
        </ol>
    );
}
