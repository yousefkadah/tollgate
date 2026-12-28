/** A piece of what an AI wrote. */
export type Piece = { text: string; strong: boolean; code: boolean };

/** Lines that belong together, or longer code. */
export type Block = { pieces: Piece[] } | { code: string };

const CODE = /(`[^`\n]+`)/;
const CODE_OR_BOLD = /(`[^`\n]+`|\*\*[^*\n]+\*\*)/;

const coded = (text: string, strong: boolean): Piece[] =>
    text
        .split(CODE)
        .filter(Boolean)
        .map((part) => {
            const code = CODE.test(part);
            return { text: code ? part.slice(1, -1) : part, strong, code };
        });

function piecesOf(lines: string): Piece[] {
    return lines
        .split(CODE_OR_BOLD)
        .filter(Boolean)
        .flatMap((part) =>
            part.length > 4 && part.startsWith('**') && part.endsWith('**')
                ? coded(part.slice(2, -2), true)
                : coded(part, false),
        );
}

/** What an AI wrote, by its blank lines and its signs for lists, titles, bold words and code. Every other sign stays. */
export function blocksOf(text: string): Block[] {
    const blocks: Block[] = [];
    let lines: string[] = [];
    let isCode = false;
    const close = () => {
        const whole = lines.join('\n');
        lines = [];
        if (whole.trim()) blocks.push(isCode ? { code: whole } : { pieces: piecesOf(whole) });
    };
    for (const line of text.split('\n')) {
        if (/^\s*```/.test(line)) {
            close();
            isCode = !isCode;
        } else if (isCode) {
            lines.push(line);
        } else if (line.trim()) {
            const title = /^#{1,6} +(.+)$/.exec(line)?.[1].replaceAll('**', '');
            lines.push(title ? `**${title}**` : line.replace(/^(\s*)[-*] /, '$1• '));
        } else {
            close();
        }
    }
    close();
    return blocks;
}
