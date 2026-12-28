import { describe, expect, it } from 'vite-plus/test';

import { blocksOf } from './blocks';

const plain = (text: string) => ({ text, strong: false, code: false });
const strong = (text: string) => ({ text, strong: true, code: false });
const code = (text: string, bold = false) => ({ text, strong: bold, code: true });

describe('what an AI wrote', () => {
    it('is laid out in paragraphs, with its bold words and its code', () => {
        expect(blocksOf('I changed `api/coupon.sh`.\n\n**Not done:** the tests.')).toEqual([
            { pieces: [plain('I changed '), code('api/coupon.sh'), plain('.')] },
            { pieces: [strong('Not done:'), plain(' the tests.')] },
        ]);
    });

    it('keeps its lines and lists', () => {
        expect(blocksOf('Two things:\n- one\n  * `two`\n1. three')).toEqual([
            { pieces: [plain('Two things:\n• one\n  • '), code('two'), plain('\n1. three')] },
        ]);
    });

    it('has titles in bold', () => {
        expect(blocksOf('## What I did\nNothing')).toEqual([{ pieces: [strong('What I did'), plain('\nNothing')] }]);
        expect(blocksOf('### **Bold** and `code`')).toEqual([{ pieces: [strong('Bold and '), code('code', true)] }]);
    });

    it('takes stars in code for what they are', () => {
        expect(blocksOf('Only `src/**` and `docs/**` changed')).toEqual([
            { pieces: [plain('Only '), code('src/**'), plain(' and '), code('docs/**'), plain(' changed')] },
        ]);
        expect(blocksOf('**`cart.html`**')).toEqual([{ pieces: [code('cart.html', true)] }]);
    });

    it('keeps longer code as it is, also where its end is missing', () => {
        expect(blocksOf('Run:\n```sh\n# not a title\n\nls **\n```\nDone')).toEqual([
            { pieces: [plain('Run:')] },
            { code: '# not a title\n\nls **' },
            { pieces: [plain('Done')] },
        ]);
        expect(blocksOf('```\nhalf')).toEqual([{ code: 'half' }]);
    });

    it('leaves nothing out that it can’t read', () => {
        for (const text of ['a * b ** c', '`', '**', '[a link](https://example.com)', '| a | b |', '#hash', '---']) {
            expect(blocksOf(text)).toEqual([{ pieces: [plain(text)] }]);
        }
        expect(blocksOf(' \n\n')).toEqual([]);
    });
});
