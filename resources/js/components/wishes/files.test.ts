import { describe, expect, test } from 'vite-plus/test';

import { inWords, speaksOfAFile, tooMuch } from './files';

describe('words that speak of a file', () => {
    test.each([
        'The attached page shows how it should look.',
        'Make it look like the picture.',
        'See the PDF for the prices.',
        'Build what is in our draft.pdf',
        'The tour is in tour_v2 (1).html, please use it',
        'Die Preise stehen im Anhang.',
        'Voir la pièce jointe.',
        'Los precios van adjuntos.',
        'העיצוב בקובץ המצורף',
        'التصميم في الملف',
    ])('“%s” does', (words) => expect(speaksOfAFile(words)).toBe(true));

    test.each([
        'Shops can show ads to their customers.',
        'An ad is a picture, and a tap opens its link.',
        'People can upload a file to a client.',
        'Use the page at https://example.com/help/start.html',
        'The error is in src/app.tsx',
        '',
    ])('“%s” does not', (words) => expect(speaksOfAFile(words)).toBe(false));
});

test('files that are too many or too large are said before they are sent', () => {
    const room = { files: 2, bytes: 3 * 1024 * 1024 };
    const file = { size: 2 * 1024 * 1024 };
    expect(tooMuch([file], room)).toBeNull();
    expect(tooMuch([file, file], room)).toBe('Together the files may have at most 3 MB.');
    expect(tooMuch([{ size: 1 }, { size: 1 }, { size: 1 }], room)).toBe('At most 2 files go along with a wish.');
    expect([12, 4096, 1.5 * 1024 * 1024].map(inWords)).toEqual(['12 bytes', '4 KB', '1.5 MB']);
});
