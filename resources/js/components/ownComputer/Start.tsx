import { Form } from '@inertiajs/react';

import { Icon } from '../icons';

const look =
    'flex h-10 items-center justify-center gap-1.5 rounded-lg px-4 text-sm font-medium whitespace-nowrap disabled:opacity-60';

/** Starts the person's own Claude Code on their run with one press, from where the page tells of it. */
export function StartClaude({ runId, says = 'Start Claude Code' }: { runId: number; says?: string }) {
    return (
        <Form action={`/runs/${runId}/claude`} method="post" options={{ preserveScroll: true }} className="flex-1">
            {({ errors, processing }) => (
                <>
                    <button
                        type="submit"
                        disabled={processing}
                        className={`${look} w-full bg-sign text-white hover:bg-sign-deep`}
                    >
                        <Icon name="runs" className="size-4" />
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
