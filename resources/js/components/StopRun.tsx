import { Form } from '@inertiajs/react';

/** Says what stopping a run does, and stops it. */
export function StopRun({
    runId,
    says,
    stop,
    keep,
    onKeep,
}: {
    runId: number;
    says: string;
    stop: string;
    keep: string;
    onKeep: () => void;
}) {
    return (
        <Form action={`/runs/${runId}/stop`} method="post">
            {({ processing }) => (
                <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
                    <span className="min-w-0 flex-1 basis-60 text-muted">{says}</span>
                    <button
                        type="submit"
                        disabled={processing}
                        className="rounded-lg bg-stop px-3 py-1.5 font-medium text-white hover:brightness-95 disabled:opacity-60"
                    >
                        {stop}
                    </button>
                    <button
                        type="button"
                        onClick={onKeep}
                        className="rounded-lg border border-rule bg-white px-3 py-1.5 hover:bg-paper"
                    >
                        {keep}
                    </button>
                </div>
            )}
        </Form>
    );
}
