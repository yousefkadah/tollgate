import { afterEach, beforeEach, expect, test, vi } from 'vite-plus/test';

import { leaving } from './leaving';

const page = new EventTarget();

beforeEach(() => {
    vi.useFakeTimers();
    vi.stubGlobal('window', page);
});
afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
});

/** Whether the wait is over, asked again after `ms`. */
function watched() {
    const go = vi.fn();
    let over = false;
    void leaving(go).then(() => (over = true));
    expect(go).toHaveBeenCalledOnce();
    return async (ms: number) => {
        await vi.advanceTimersByTimeAsync(ms);
        return over;
    };
}

test('a button stays busy until the page it opens is there', async () => {
    const over = watched();
    expect(await over(5_000)).toBe(false);
    page.dispatchEvent(new Event('pagehide'));
    expect(await over(0)).toBe(true);
});

test('it works again when the page never opens', async () => {
    const over = watched();
    expect(await over(19_000)).toBe(false);
    expect(await over(2_000)).toBe(true);
});
