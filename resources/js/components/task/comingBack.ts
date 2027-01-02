import type { Provider } from '../../types';

/** Where someone was when they left to connect a service, for the page that connects it. */
export interface Left {
    provider: Provider;
    path: string;
    /** What they go back to, such as `your wish`. */
    to: string;
}

const UNDER = 'tollgate:left';

/** Whoever takes longer meant to do something else. */
const WITHIN_MS = 60 * 60 * 1000;

/** Notes that someone leaves `path` to connect `provider`. */
export function leave(left: Left) {
    try {
        sessionStorage.setItem(UNDER, JSON.stringify({ ...left, at: Date.now() }));
    } catch {
        // They go back by themselves.
    }
}

/** Where they were, if they left from somewhere a while ago. */
export function leftFrom(now = Date.now()): Left | null {
    try {
        const left = JSON.parse(sessionStorage.getItem(UNDER) ?? 'null') as (Left & { at: number }) | null;
        if (!left || now - left.at > WITHIN_MS || !/^\/[a-z]/.test(left.path)) return null;
        return { provider: left.provider, path: left.path, to: left.to };
    } catch {
        return null;
    }
}

/** They are back, or stay. */
export function arrive() {
    try {
        sessionStorage.removeItem(UNDER);
    } catch {
        // Then nothing was noted.
    }
}
