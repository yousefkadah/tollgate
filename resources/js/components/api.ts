import { begin } from './busy';

/**
 * Asks this server, as Inertia does: with the session, and the token that proves the page is ours.
 * Throws what went wrong in words for the person, or `failed` when the server doesn't say.
 */
export async function send(
    method: string,
    path: string,
    failed: string,
    body?: unknown,
): Promise<Record<string, unknown>> {
    const done = begin();
    try {
        return await ask(method, path, failed, body);
    } finally {
        done();
    }
}

async function ask(method: string, path: string, failed: string, body?: unknown): Promise<Record<string, unknown>> {
    const token = /(?:^|; )XSRF-TOKEN=([^;]*)/.exec(document.cookie)?.[1] ?? '';
    const response = await fetch(path, {
        method,
        headers: {
            accept: 'application/json',
            'content-type': 'application/json',
            'x-xsrf-token': decodeURIComponent(token),
        },
        body: body === undefined ? undefined : JSON.stringify(body),
    });
    const answer = (await response.json().catch(() => ({}))) as Record<string, unknown>;
    if (response.ok) return answer;
    const errors = answer.errors as Record<string, string | string[]> | undefined;
    const first = Object.values(errors ?? {})
        .flat()
        .at(0);
    if (first) throw new Error(first);
    if (response.status === 429) throw new Error('That was a lot at once. Wait a minute.');
    if (response.status === 401 || response.status === 419) throw new Error('Your session ended. Load the page again.');
    throw new Error(typeof answer.message === 'string' ? answer.message : failed);
}

export const words = (error: unknown) =>
    error instanceof TypeError ? 'Tollgate could not be reached.' : error instanceof Error ? error.message : '';
