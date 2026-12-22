import type { ReactNode } from 'react';

import { type ProjectUse, columnsOf } from './columns';

const WIDE = 208;
const TALL = 56;
const ACROSS = 88;
const DOWN = 16;
const LANE = 14;

/** How a card stands to the chosen one. */
export type Look = 'plain' | 'chosen' | 'near' | 'far';

/** Linked things in columns, what is used on the left and what uses it to its right. */
export function Picture<P extends { id: number }>({
    items,
    uses,
    chosen,
    choose,
    card,
}: {
    items: P[];
    uses: ProjectUse[];
    chosen: number | null;
    choose: (id: number) => void;
    /** Fills a space 208 pixels wide and 56 tall. */
    card: (item: P, look: Look) => ReactNode;
}) {
    const columns = columnsOf(items, uses);
    const most = Math.max(...columns.map((column) => column.length));
    const height = most * (TALL + DOWN) - DOWN;
    const width = columns.length * (WIDE + ACROSS) - ACROSS;
    const at = new Map(
        columns.flatMap((column, x) => {
            const top = (height - (column.length * (TALL + DOWN) - DOWN)) / 2;
            return column.map((item, y) => [item.id, { x: x * (WIDE + ACROSS), y: top + y * (TALL + DOWN) }] as const);
        }),
    );
    // A link past a column runs below the cards, each in a lane of its own.
    const long = uses.filter((use) => {
        const [from, to] = [at.get(use.used_project_id), at.get(use.project_id)];
        return from && to && Math.abs(to.x - from.x) !== WIDE + ACROSS;
    });
    const whole = height + (long.length > 0 ? DOWN + long.length * LANE : 0);
    const touches = (use: ProjectUse) => use.project_id === chosen || use.used_project_id === chosen;
    const near = new Set(uses.filter(touches).flatMap((use) => [use.project_id, use.used_project_id]));
    const look = (id: number): Look =>
        chosen === null ? 'plain' : id === chosen ? 'chosen' : near.has(id) ? 'near' : 'far';
    return (
        <div className="overflow-x-auto rounded-xl border border-rule bg-paper p-5">
            <div className="relative mx-auto" style={{ width, height: whole }}>
                <svg width={width} height={whole} className="absolute inset-0 overflow-visible" aria-hidden="true">
                    {uses.map((use) => {
                        const from = at.get(use.used_project_id);
                        const to = at.get(use.project_id);
                        if (!from || !to) return null;
                        const [x1, y1, x2, y2] = [from.x + WIDE, from.y + TALL / 2, to.x, to.y + TALL / 2];
                        const lane = height + DOWN + long.indexOf(use) * LANE;
                        // One that runs back, closing a circle, turns in the margin around the map.
                        const back = x2 < x1;
                        const bend = back ? 18 : ACROSS / 2;
                        const run = back ? 0 : ACROSS;
                        const way = long.includes(use)
                            ? `C${x1 + bend} ${y1} ${x1 + bend} ${lane} ${x1 + run} ${lane} L${x2 - run} ${lane} C${x2 - bend} ${lane} ${x2 - bend} ${y2} ${x2 - 7} ${y2}`
                            : `C${x1 + bend} ${y1} ${x2 - bend} ${y2} ${x2 - 7} ${y2}`;
                        const on = chosen !== null && touches(use);
                        return (
                            <g
                                key={use.id}
                                className={on ? 'text-sign' : 'text-muted'}
                                opacity={chosen && !on ? 0.2 : 1}
                            >
                                <path
                                    d={`M${x1} ${y1} ${way}`}
                                    fill="none"
                                    stroke="currentColor"
                                    strokeWidth={on ? 2.5 : 1.5}
                                />
                                <path
                                    d={`M${x2 - 8} ${y2 - 5} L${x2} ${y2} L${x2 - 8} ${y2 + 5} Z`}
                                    fill="currentColor"
                                />
                            </g>
                        );
                    })}
                </svg>
                <ul>
                    {items.map((item) => {
                        const place = at.get(item.id)!;
                        return (
                            <li key={item.id} className="absolute" style={{ left: place.x, top: place.y, width: WIDE }}>
                                <button
                                    type="button"
                                    aria-pressed={item.id === chosen}
                                    onClick={() => choose(item.id)}
                                    className="block w-full"
                                >
                                    {card(item, look(item.id))}
                                </button>
                            </li>
                        );
                    })}
                </ul>
            </div>
        </div>
    );
}
