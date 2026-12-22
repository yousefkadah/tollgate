import { expect, test } from 'vite-plus/test';

import { type Part, type Suggestion, shows } from './types';

const part = (path: string | null): Part => ({ name: 'orders', does: 'Takes an order.', path, uses: [] });
const suggestion = { places: [{ path: 'src/orders/total.rs', line: 4 }] } as Suggestion;

test('a suggestion shows in the part its places are in', () => {
    expect(shows(suggestion, part('src/orders'))).toBe(true);
    expect(shows(suggestion, part('src/orders/total.rs'))).toBe(true);
    // Not in one whose name only starts the same, nor in one without a place.
    expect(shows(suggestion, part('src/order'))).toBe(false);
    expect(shows(suggestion, part(null))).toBe(false);
});
