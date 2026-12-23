import type { Finding, Severity, Verdict } from '../../types';
import { Text } from './Text';

/** What one AI reviewer found, with who found it. */
export interface Note extends Finding {
    reviewer: string;
}

export const notesOf = (reviews: Verdict[]): Note[] =>
    reviews.flatMap(({ reviewer, findings }) => findings.map((finding) => ({ ...finding, reviewer })));

const looks: Record<Severity, string> = {
    low: 'bg-sign/10 text-sign-deep',
    medium: 'bg-amber/20 text-ink',
    high: 'bg-stop/10 text-stop',
    critical: 'bg-stop text-white',
};

const rank: Severity[] = ['low', 'medium', 'high', 'critical'];

export function SeverityBadge({ severity }: { severity: Severity }) {
    return (
        <span
            className={`h-fit w-16 shrink-0 rounded px-1.5 py-0.5 text-center text-xs font-medium ${looks[severity]}`}
        >
            {severity}
        </span>
    );
}

/** Findings beside the code they are about, or above it: then `loose`, and each names its line. */
export function Notes({ notes, loose = false }: { notes: Note[]; loose?: boolean }) {
    return (
        <ul className="space-y-2 border-y border-rule bg-paper px-3 py-2.5 font-sans text-sm leading-5 sm:pl-14">
            {notes.map((note, index) => (
                <li key={index} className="flex gap-3 rounded-lg border border-rule bg-white px-3 py-2">
                    <SeverityBadge severity={note.severity} />
                    <div className="min-w-0 flex-1">
                        <p className="[overflow-wrap:anywhere] whitespace-pre-line">
                            <Text text={note.message} />
                        </p>
                        <p className="mt-0.5 text-xs text-muted">
                            <Text text={note.reviewer} />, an AI reviewer
                            {loose && note.line !== null && `, about line ${note.line}`}
                        </p>
                    </div>
                </li>
            ))}
        </ul>
    );
}

/** How many findings a file has, in the colour of the worst. */
export function NoteCount({ notes }: { notes: Note[] }) {
    if (notes.length === 0) return null;
    const worst = rank[Math.max(...notes.map((note) => rank.indexOf(note.severity)))];
    const says = `${notes.length} finding${notes.length === 1 ? '' : 's'}, the worst ${worst}`;
    return (
        <span
            title={says}
            className={`flex h-5 min-w-5 shrink-0 items-center justify-center rounded-full px-1.5 text-xs font-medium tabular-nums ${looks[worst]}`}
        >
            <span aria-hidden="true">{notes.length}</span>
            <span className="sr-only">{says}</span>
        </span>
    );
}
