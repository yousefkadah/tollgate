import { router } from '@inertiajs/react';

import type { ModelRoute } from '../../types';
import { Icon } from '../icons';

type Values = Pick<
    ModelRoute,
    | 'provider'
    | 'model'
    | 'base_url'
    | 'input_price'
    | 'output_price'
    | 'max_data_class'
    | 'credential'
    | 'run_token_limit'
>;

/** What someone asked to change about a route, until a second person agrees. */
export interface AskedValues {
    values: Values;
    /** Which values these are, so that agreeing means these and no later ones. */
    stamp: string;
    /** `null` once whoever asked has no account anymore. */
    by: string | null;
    yours: boolean;
    may_approve: boolean;
}

const dollars = (price: number) => `$${(price / 1_000_000).toFixed(2)}`;

const lines: { key: keyof Values; label: string; reach?: true }[] = [
    { key: 'base_url', label: 'Server', reach: true },
    { key: 'credential', label: 'Key', reach: true },
    { key: 'max_data_class', label: 'Sees code up to', reach: true },
    { key: 'provider', label: 'API' },
    { key: 'model', label: 'Model' },
    { key: 'input_price', label: 'Million tokens in' },
    { key: 'output_price', label: 'Million tokens out' },
    { key: 'run_token_limit', label: 'Tokens a run' },
];

const said = (values: Values, key: keyof Values) => {
    if (key === 'input_price' || key === 'output_price') return dollars(values[key]);
    return key === 'run_token_limit' && values[key] === null ? 'No limit' : String(values[key]);
};

/** Where code would go and on whose key, before and after, for whoever may agree to it. */
export function Asked({ route, asked }: { route: ModelRoute; asked: AskedValues }) {
    const fresh = !route.in_force;
    const shown = lines.filter(({ key }) => fresh || said(route, key) !== said(asked.values, key));
    return (
        <div
            className={`mt-3 rounded-lg border p-3 text-sm ${asked.may_approve ? 'border-amber bg-amber/10' : 'border-rule bg-paper/60'}`}
        >
            <p className="flex items-center gap-2 font-medium">
                <Icon name="waiting" className="size-4 shrink-0" />
                {fresh ? 'New, and not in use yet' : 'A change waits'}
            </p>
            <dl className="mt-2 space-y-1.5 text-xs">
                {shown.map(({ key, label, reach }) => (
                    <div key={key}>
                        <dt className="text-muted">{label}</dt>
                        <dd className="[overflow-wrap:anywhere]">
                            {!fresh && (
                                <>
                                    <span className="text-muted line-through">{said(route, key)}</span>
                                    <Icon name="arrow" className="mx-1 inline size-3" />
                                </>
                            )}
                            <span className={reach ? 'font-medium' : ''}>{said(asked.values, key)}</span>
                        </dd>
                    </div>
                ))}
            </dl>
            <p className="mt-2 text-xs text-muted">
                {asked.yours
                    ? 'You asked. Someone else who approves rules has to agree.'
                    : asked.by === null
                      ? 'Whoever asked has no account anymore, so it has to be asked for again.'
                      : `${asked.by} asks.${asked.may_approve ? '' : ' Someone else who approves rules has to agree.'}`}
            </p>
            <div className="mt-3 flex flex-wrap gap-2">
                {asked.may_approve && (
                    <button
                        type="button"
                        onClick={() =>
                            router.post(
                                `/routes/${route.id}/approval`,
                                { stamp: asked.stamp },
                                { preserveScroll: true },
                            )
                        }
                        className="flex min-h-9 items-center gap-1.5 rounded-lg bg-sign px-3 font-medium text-white hover:bg-sign-deep"
                    >
                        <Icon name="check" />
                        Agree
                    </button>
                )}
                <button
                    type="button"
                    onClick={() => router.delete(`/routes/${route.id}/approval`, { preserveScroll: true })}
                    className="min-h-9 rounded-lg border border-rule bg-white px-3 font-medium hover:border-stop hover:text-stop"
                >
                    {asked.yours ? 'Take it back' : 'Turn it down'}
                </button>
            </div>
        </div>
    );
}
