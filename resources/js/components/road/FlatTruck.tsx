import type { ReactNode } from 'react';

/** A truck seen from the side, with its load drawn on top of it: from 5 to 63 across, down to 22. */
export function FlatTruck({
    moving,
    turned = false,
    className,
    children,
}: {
    moving: boolean;
    /** Whether it drives back. */
    turned?: boolean;
    className: string;
    children: ReactNode;
}) {
    return (
        <svg viewBox="0 0 104 48" className={`${className} ${turned ? '-scale-x-100' : ''}`}>
            {children}
            <path d="M3 23h62v9H3z" className="fill-sign-deep stroke-ink" strokeWidth={2} />
            <path
                d="M66 32V7a3 3 0 0 1 3-3h13a4 4 0 0 1 3.2 1.6L96 18a5 5 0 0 1 1 3v8a3 3 0 0 1-3 3z"
                className="fill-sign stroke-ink"
                strokeWidth={2}
                strokeLinejoin="round"
            />
            <path d="M73 10h8.5l6.5 8.5H73z" className="fill-white" />
            {[18, 50, 82].map((x) => (
                <g key={x} transform={`translate(${x} 36)`}>
                    <g className={moving ? 'motion-safe:animate-spin' : ''}>
                        <circle r={8.5} className="fill-ink stroke-white" strokeWidth={2.5} />
                        <path d="M-3.5 0h7M0-3.5v7" className="stroke-white" strokeWidth={2} />
                    </g>
                </g>
            ))}
        </svg>
    );
}

/** The road it drives on, at the foot of whatever holds both. */
export const FlatRoadway = ({ className }: { className: string }) => (
    <div className={`absolute inset-x-0 bottom-0 bg-ink ${className}`}>
        <span className="absolute inset-x-0 top-1/2 border-t-2 border-dashed border-white/45" />
    </div>
);
