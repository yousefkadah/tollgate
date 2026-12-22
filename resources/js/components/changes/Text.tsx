import { seen } from './patch';

/** Text with characters that hide or reorder it shown by their code. */
export function Text({ text }: { text: string }) {
    return seen(text).map((part, index) =>
        part.hidden ? (
            <span
                key={index}
                title="A character you wouldn’t see"
                className="mx-0.5 rounded bg-amber px-1 font-sans text-[11px] font-medium text-ink"
            >
                {part.hidden}
            </span>
        ) : (
            part.text
        ),
    );
}
