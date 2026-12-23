/** One agent writes the tests, a wall with a lock on it, and another agent writes the code. */
export function Pair({ on, className = 'h-12 w-30' }: { on: boolean; className?: string }) {
    const way = on ? 'map-flow stroke-live' : 'stroke-rule';
    const solid = on ? 'fill-sign' : 'fill-muted/50';
    return (
        <svg viewBox="0 0 120 48" className={`shrink-0 ${className}`} aria-hidden="true">
            <path
                d="M32 24 H50 M70 24 H84 M102 24 H112"
                fill="none"
                strokeWidth="2"
                strokeDasharray={on ? '6 5' : undefined}
                className={way}
            />
            {/* A list with ticks for the tests, and brackets for the code. */}
            <rect x="8" y="13" width="24" height="22" rx="5" className={solid} />
            <path
                d="M13 20l2 2 3.5-4M21 20h6M13 28l2 2 3.5-4M21 28h6"
                fill="none"
                strokeWidth="1.6"
                strokeLinecap="round"
                strokeLinejoin="round"
                className="stroke-white"
            />
            <path
                d="M60 3 V13 M60 35 V45"
                fill="none"
                strokeWidth="2.5"
                strokeLinecap="round"
                className={on ? 'stroke-sign' : 'stroke-muted/50'}
            />
            <path
                d="M56 22v-3a4 4 0 0 1 8 0v3"
                fill="none"
                strokeWidth="2"
                className={on ? 'stroke-sign' : 'stroke-muted/50'}
            />
            <rect x="52.5" y="21" width="15" height="11" rx="2.5" className={solid} />
            <rect x="84" y="14" width="18" height="20" rx="5" className={solid} />
            <path
                d="M91 20.5L87.8 24l3.2 3.5M95 20.5l3.2 3.5-3.2 3.5"
                fill="none"
                strokeWidth="1.6"
                strokeLinecap="round"
                strokeLinejoin="round"
                className="stroke-white"
            />
            <circle cx="114" cy="24" r="4" className={on ? 'fill-amber' : 'fill-muted/50'} />
        </svg>
    );
}
