import { Form } from '@inertiajs/react';

import { Icon } from '../icons';
import { type StepperItem, Stepper } from '../progress';

/** What Claude Code is sent to work out: a place it hasn't read, or what there is of one. */
export type Sent =
    | { host: string; repo: string; integration_id?: number | null }
    /** The prepared project it goes on from. */
    | { suggestion_id: number };

/** Sends the person's own Claude Code off with one press. It reads, and Tollgate tries what it says. */
export function LetClaude({ organization, sent, says }: { organization: number; sent: Sent; says: string }) {
    return (
        <Form
            action={`/organizations/${organization}/project-preparations`}
            method="post"
            options={{ preserveScroll: 'errors' }}
        >
            {({ errors, processing }) => (
                <>
                    {Object.entries(sent).map(
                        ([name, value]) =>
                            value != null && <input key={name} type="hidden" name={name} value={String(value)} />,
                    )}
                    <button
                        type="submit"
                        disabled={processing}
                        className="flex min-h-10 items-center gap-1.5 rounded-lg bg-sign px-4 text-sm font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                    >
                        <Icon name="autopilot" />
                        {says}
                    </button>
                    {errors.claude && (
                        <p role="alert" className="mt-2 text-sm text-stop">
                            {errors.claude}
                        </p>
                    )}
                </>
            )}
        </Form>
    );
}

const ahead: StepperItem[] = [
    { label: 'Claude reads', detail: 'the code and its CI', state: 'waiting' },
    { label: 'Image', detail: 'with its packages', state: 'waiting' },
    { label: 'Checks', detail: 'must pass', state: 'waiting' },
    { label: 'Broken code', detail: 'must be noticed', state: 'waiting' },
    { label: 'You add it', detail: 'once you have read it', state: 'waiting' },
];

/** The first choice of whoever adds a project: nobody has to guess how its changes are checked. */
export function FillsItIn({
    organization,
    sent,
    known,
    self,
}: {
    organization: number;
    sent: Sent;
    /** Whether Tollgate has a guess of its own to start the form from. */
    known: boolean;
    /** Shows the form instead. */
    self: () => void;
}) {
    return (
        <div>
            <div className="mb-5 rounded-lg bg-paper p-4">
                <Stepper items={ahead} />
            </div>
            <div className="flex flex-wrap items-start gap-x-4 gap-y-3">
                <LetClaude organization={organization} sent={sent} says="Let Claude fill this in" />
                <button
                    type="button"
                    onClick={self}
                    className="min-h-10 rounded-lg px-3 text-sm font-medium text-sign hover:bg-paper"
                >
                    Fill it in yourself
                </button>
            </div>
            <p className="mt-3 max-w-prose text-sm text-muted">
                It uses your own Claude plan, only reads a copy, and may take a while. You can close this page
                meanwhile. Nothing is added until you say so.
                {!known && ' Tollgate has no guess of its own for this one, so Claude is the quicker way.'}
            </p>
        </div>
    );
}
