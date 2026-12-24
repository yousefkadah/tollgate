import { initials, personColor } from './roles';

const sizes = { small: 'size-7 text-[11px]', line: 'size-8 text-xs', medium: 'size-10 text-sm' };

/** A person's two letters on their color, the same wherever they are named. Their name stands beside it. */
export function PersonMark({ id, name, size = 'medium' }: { id: number; name: string; size?: keyof typeof sizes }) {
    return (
        <span
            aria-hidden="true"
            style={{ backgroundColor: personColor(id) }}
            className={`flex shrink-0 items-center justify-center rounded-full font-semibold text-white ${sizes[size]}`}
        >
            {initials(name)}
        </span>
    );
}
