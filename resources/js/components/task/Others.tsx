import type { ReactNode } from 'react';

import { Icon } from '../icons';
import type { Told } from '../map/story';
import type { Figure } from './road';

/** The card of somebody at a task's road who is no agent: Tollgate, or whoever the road ends with. */
export function OtherCard({
    figure: { icon, name, does },
    onClose,
    children,
}: {
    figure: Figure;
    onClose: () => void;
    children: ReactNode;
}) {
    return (
        <div className="p-4 sm:p-5">
            <div className="mb-3 flex items-start gap-3">
                <span className="flex size-10 shrink-0 items-center justify-center rounded-lg border border-rule bg-white text-sign">
                    <Icon name={icon} className="size-5" />
                </span>
                <div className="min-w-0 flex-1">
                    <h2 className="text-lg leading-snug font-semibold break-words">{name}</h2>
                    <p className="text-sm text-muted">{does}</p>
                </div>
                <button
                    type="button"
                    onClick={onClose}
                    aria-label="Close"
                    className="-mt-1 -mr-1 flex size-9 shrink-0 items-center justify-center rounded-lg text-muted hover:bg-paper hover:text-ink"
                >
                    <Icon name="close" className="size-4" />
                </button>
            </div>
            {children}
        </div>
    );
}

/** What somebody gets, gives and can't do, as rows. */
export function Rows({ rows }: { rows: [label: string, says: string][] }) {
    return (
        <dl className="text-sm">
            {rows.map(([label, says]) => (
                <div key={label} className="grid gap-x-3 border-t border-rule py-2 @sm:grid-cols-[6.5rem_1fr]">
                    <dt className="font-medium">{label}</dt>
                    <dd className="min-w-0 break-words">{says}</dd>
                </div>
            ))}
        </dl>
    );
}

/** What whoever a task's road ends with gets of it, and what they can do. */
export function personRows({ run, mayDecide, project }: Told): [string, string][] {
    if (run.team_run_id !== null) {
        return [
            ['Gets', 'The files of this part, as Tollgate compared them.'],
            ['Gives', 'One change, put together from every part.'],
        ];
    }
    if (run.mode !== 'build') {
        return [
            ['Gets', run.mode === 'analyze' ? 'What the agent found.' : 'The change, to read and to take.'],
            ['Gives', 'Nothing has to be approved, since nothing is delivered from a run like this.'],
        ];
    }
    const to = project.code_host === 'local' ? 'your folder' : 'your repository';
    return [
        ['Gets', 'The exact change, what the checks said and what every checker found.'],
        ['Gives', 'A yes, notes to send it back with, or a no.'],
        [
            'Without it',
            `Nothing reaches ${to}. ${mayDecide ? 'No agent can say yes for you.' : 'No agent can say yes.'}`,
        ],
    ];
}
