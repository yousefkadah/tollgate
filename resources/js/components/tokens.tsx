/** The credential of a route that people's own ChatGPT plans pay for. */
export const OWN_PLAN = 'plan:chatgpt';

/** Tokens as people read them: 812, 41K, 2.5M. */
export function tokens(count: number): string {
    const short = (value: number, unit: string) =>
        `${value >= 100 ? Math.round(value) : Number(value.toFixed(1))}${unit}`;
    if (count >= 999_500) return short(count / 1_000_000, 'M');
    if (count >= 1_000) return short(count / 1_000, 'K');
    return `${count}`;
}

/** How much of a limit is used, as one bar that turns amber when little is left. */
export function UsageBar({ used, limit, label }: { used: number; limit: number | null; label: string }) {
    const share = limit === null ? 0 : limit === 0 ? 100 : Math.min(100, (used / limit) * 100);
    return (
        <div className="h-2.5 overflow-hidden rounded-full bg-paper" role="img" aria-label={label} title={label}>
            {share > 0 && (
                <div
                    className={`h-full rounded-full ${share >= 80 ? 'bg-amber' : 'bg-sign'}`}
                    style={{ width: `${Math.max(share, 1.5)}%` }}
                />
            )}
        </div>
    );
}
