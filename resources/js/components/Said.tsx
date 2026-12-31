import { type Piece, blocksOf } from './blocks';
import { Text } from './changes/Text';

/** What an AI wrote, laid out as it meant it. There is nothing in it to click, and what would hide in it shows. */
export function Said({ text }: { text: string }) {
    return (
        <div className="space-y-2 break-words">
            {blocksOf(text).map((block, index) =>
                'code' in block ? (
                    <pre
                        key={index}
                        className="overflow-x-auto rounded-md bg-ink/5 px-2.5 py-2 font-mono text-[0.85em]"
                    >
                        <Text text={block.code} />
                    </pre>
                ) : (
                    <p key={index} dir="auto" className="whitespace-pre-wrap">
                        {block.pieces.map((piece, at) => (
                            <Part key={at} piece={piece} />
                        ))}
                    </p>
                ),
            )}
        </div>
    );
}

function Part({ piece: { text, strong, code } }: { piece: Piece }) {
    const words = code ? (
        <code className="rounded bg-ink/5 px-1 py-0.5 font-mono text-[0.85em]">
            <Text text={text} />
        </code>
    ) : (
        <Text text={text} />
    );
    return strong ? <strong className="font-semibold">{words}</strong> : words;
}
