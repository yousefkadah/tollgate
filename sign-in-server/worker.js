/**
 * Tollgate's sign-in server, for services that let only an app with a secret sign people in.
 *
 * Tollgate runs on people's own computers and everyone can read its code, so a secret in it would be none. This
 * server keeps the secrets instead. To a Tollgate it looks like a service that needs none: OAuth 2 with PKCE.
 *
 *     Tollgate   → /bitbucket/authorize → Bitbucket, where the person allows it
 *     Bitbucket  → /bitbucket/back      → the Tollgate on that person's own computer
 *     Tollgate   → /bitbucket/token     → Bitbucket, with the secret added
 *
 * It stores nothing and writes nothing down. What it has to know again later travels along, sealed, and only this
 * server can open it.
 *
 * It sends people back only to their own computer, and from each service to a page of its own. A link that somebody
 * made up can't lead their access anywhere else, and a Tollgate can't be tricked into handing one service's answer
 * to another. What this server can't tell is a Tollgate from another program on that computer, or from a page that
 * one shows: they get access too, if the person allows it at the service.
 *
 * It runs on Cloudflare Workers, or on anything else that calls `fetch(request, env)`. See README.md.
 */

const services = {
    bitbucket: {
        name: 'Bitbucket',
        authorize: 'https://bitbucket.org/site/oauth2/authorize',
        token: 'https://bitbucket.org/site/oauth2/access_token',
        /** Shows its page also to a person who allowed Tollgate before. Without that, others could get in unseen. */
        asks: { prompt: 'consent' },
        id: 'BITBUCKET_ID',
        secret: 'BITBUCKET_SECRET',
        /** The page of a Tollgate that its answers are for, and no other service's. */
        comesBackTo: '/integrations/callback/bitbucket.org',
        renews: true,
        /** What of the service's answer a Tollgate gets. */
        passesOn: ({ access_token, refresh_token, expires_in }) =>
            access_token && { access_token, refresh_token, expires_in, token_type: 'bearer' },
    },
    slack: {
        name: 'Slack',
        authorize: 'https://slack.com/oauth/v2/authorize',
        token: 'https://slack.com/api/oauth.v2.access',
        asks: { scope: 'incoming-webhook' },
        id: 'SLACK_ID',
        secret: 'SLACK_SECRET',
        comesBackTo: '/notifications/slack',
        renews: false,
        // The address of one channel is all that is needed. The app's own token stays behind.
        passesOn: ({ incoming_webhook: chosen, team }) =>
            chosen?.url && {
                incoming_webhook: { url: chosen.url, channel: chosen.channel },
                team: { name: team?.name },
            },
    },
};

/** What says that a service has a problem of its own. Slack says so with a 200. */
const FAULTS = [
    'server_error',
    'temporarily_unavailable',
    'fatal_error',
    'internal_error',
    'service_unavailable',
    'request_timeout',
    'ratelimited',
];

const steps = { authorize: ['GET', authorize], back: ['GET', back], token: ['POST', token] };

const MINUTE = 60_000;
/** How long a person may take at the service. Their Tollgate waits as long. */
const STARTED_LASTS = 60 * MINUTE;
/** How long the code they come back with works. Their Tollgate uses it at once. */
const CODE_LASTS = MINUTE;

export default {
    async fetch(request, env) {
        const { pathname, searchParams } = new URL(request.url);
        if (pathname === '/' && request.method === 'GET') return page(200, 'Tollgate’s sign-in server', ABOUT);
        const [name, step, ...more] = pathname.slice(1).split('/');
        const service = Object.hasOwn(services, name) && services[name];
        const [method, take] = (Object.hasOwn(steps, step) && steps[step]) || [];
        if (!service || more.length > 0 || method !== request.method) {
            return page(404, 'There is nothing here', GO_BACK);
        }
        const app = { id: env[service.id], secret: env[service.secret] };
        if (!app.id || !app.secret) {
            return page(404, `${service.name} can’t be connected this way yet`, GO_BACK);
        }
        return take(service, app, step === 'token' ? new URLSearchParams(await request.text()) : searchParams);
    },
};

/** Sends a person on to the service, if their Tollgate runs on their own computer. */
async function authorize(service, app, asked) {
    const [to, state, challenge] = ['redirect_uri', 'state', 'code_challenge'].map((name) => asked.get(name) ?? '');
    if (!isOnTheirOwnComputer(to, service)) {
        return page(400, 'This sign-in leads to another computer', `Nothing was connected. ${GO_BACK}`);
    }
    const proves = asked.get('code_challenge_method') === 'S256' && /^[\w-]{43}$/.test(challenge);
    if (!proves || asked.get('response_type') !== 'code' || !/^[\w.~-]{1,200}$/.test(state)) {
        return page(400, 'This sign-in isn’t complete', `Nothing was connected. ${GO_BACK}`);
    }
    return goTo(service.authorize, {
        client_id: app.id,
        response_type: 'code',
        ...service.asks,
        state: await seal(app, 'started', { to, state, challenge }),
    });
}

/** Sends a person who comes back from the service home to their Tollgate. */
async function back(service, app, answer) {
    const started = await open(app, 'started', answer.get('state'), STARTED_LASTS);
    if (!started) {
        return page(400, 'This sign-in is too old, or it didn’t start here', `Nothing was connected. ${GO_BACK}`);
    }
    const { to, state, challenge } = started;
    const code = answer.get('code');
    if (!code) {
        return goTo(to, { error: answer.get('error') === 'access_denied' ? 'access_denied' : 'server_error', state });
    }
    return goTo(to, { code: await seal(app, 'code', { code, to, challenge }), state });
}

/** Exchanges a code for access, or renews that, for the Tollgate that can prove it is its own. */
async function token(service, app, form) {
    const grant_type = form.get('grant_type');
    if (grant_type === 'authorization_code') {
        const allowed = await open(app, 'code', form.get('code'), CODE_LASTS);
        const own =
            allowed &&
            allowed.to === form.get('redirect_uri') &&
            allowed.challenge === (await challengeOf(form.get('code_verifier') ?? ''));
        return own ? ask(service, app, { grant_type, code: allowed.code }) : json(400, { error: 'invalid_grant' });
    }
    if (grant_type === 'refresh_token' && service.renews) {
        const refresh_token = form.get('refresh_token');
        return refresh_token ? ask(service, app, { grant_type, refresh_token }) : json(400, { error: 'invalid_grant' });
    }
    return json(400, { error: 'unsupported_grant_type' });
}

/** Asks the service with the app's secret. Nothing the service says about a problem is passed on. */
async function ask(service, app, form) {
    let status, said;
    try {
        const response = await fetch(service.token, {
            method: 'POST',
            headers: { authorization: `Basic ${btoa(`${app.id}:${app.secret}`)}`, accept: 'application/json' },
            body: new URLSearchParams(form),
            redirect: 'manual',
            signal: AbortSignal.timeout(20_000),
        });
        status = response.status;
        said = await response.json();
    } catch {
        return json(502, { error: 'temporarily_unavailable' });
    }
    const passed = status === 200 && said && service.passesOn(said);
    if (passed) return json(200, passed);
    // A Tollgate forgets a sign-in that was refused. A problem of the service or with this server's own app is no
    // reason for that.
    const problem = [200, 400, 401].includes(status) && typeof said?.error === 'string' && said.error;
    const refused = problem && !problem.includes('client') && !FAULTS.includes(problem);
    return refused ? json(400, { error: 'invalid_grant' }) : json(502, { error: 'temporarily_unavailable' });
}

function isOnTheirOwnComputer(address, service) {
    const [, page] = /^http:\/\/(?:localhost|127\.0\.0\.1)(?::\d{1,5})?(\/[a-z./]+)$/.exec(address) ?? [];
    return page === service.comesBackTo;
}

const bytes = (text) => new TextEncoder().encode(text);
const encoded = (buffer) =>
    btoa(String.fromCharCode(...new Uint8Array(buffer)))
        .replaceAll('+', '-')
        .replaceAll('/', '_')
        .replaceAll('=', '');
const decoded = (text) =>
    Uint8Array.from(atob(text.replaceAll('-', '+').replaceAll('_', '/')), (char) => char.charCodeAt(0));

const challengeOf = async (verifier) => encoded(await crypto.subtle.digest('SHA-256', bytes(verifier)));

/** The key that seals, made from the app's secret, so that there is no other one to set up and keep. */
async function keyOf({ secret }) {
    const from = await crypto.subtle.importKey('raw', bytes(secret), 'HKDF', false, ['deriveKey']);
    const how = { name: 'HKDF', hash: 'SHA-256', salt: new Uint8Array(32), info: bytes('tollgate sign-in server') };
    return crypto.subtle.deriveKey(how, from, { name: 'AES-GCM', length: 256 }, false, ['encrypt', 'decrypt']);
}

/** Seals `value` for one `purpose`, so that only this server reads it and nobody changes it on its way. */
async function seal(app, purpose, value) {
    const iv = crypto.getRandomValues(new Uint8Array(12));
    const how = { name: 'AES-GCM', iv, additionalData: bytes(purpose) };
    const sealed = await crypto.subtle.encrypt(
        how,
        await keyOf(app),
        bytes(JSON.stringify({ ...value, at: Date.now() })),
    );
    return encoded(new Uint8Array([...iv, ...new Uint8Array(sealed)]));
}

/** What was sealed for that `purpose`, unless it is too old or something else. */
async function open(app, purpose, sealed, lasts) {
    try {
        const all = decoded(sealed);
        const how = { name: 'AES-GCM', iv: all.slice(0, 12), additionalData: bytes(purpose) };
        const value = JSON.parse(
            new TextDecoder().decode(await crypto.subtle.decrypt(how, await keyOf(app), all.slice(12))),
        );
        return Date.now() - value.at <= lasts ? value : undefined;
    } catch {
        return undefined;
    }
}

const ALWAYS = {
    'cache-control': 'no-store',
    'referrer-policy': 'no-referrer',
    'x-content-type-options': 'nosniff',
};

const goTo = (address, query) =>
    new Response(null, { status: 302, headers: { ...ALWAYS, location: `${address}?${new URLSearchParams(query)}` } });

const json = (status, body) =>
    new Response(JSON.stringify(body), { status, headers: { ...ALWAYS, 'content-type': 'application/json' } });

const GO_BACK = 'Go back to your Tollgate and press Connect again.';
const ABOUT =
    'Tollgate runs on people’s own computers. When someone connects Bitbucket or Slack there, this server adds what ' +
    'those insist on: the secret of an app. It stores nothing, and sends people back only to their own computer. ' +
    '<a href="https://github.com/yousefkadah/tollgate/tree/main/sign-in-server">How it works</a>';

/** A page for a person. Its words are the ones written here, never something that was sent. */
const page = (status, title, text) =>
    new Response(
        `<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width">
<title>${title}</title>
<style>
    body { margin: 0; min-height: 100vh; display: grid; place-content: center; background: #edf5fe; color: #091540; font: 17px/1.6 system-ui, sans-serif }
    main { max-width: 34rem; padding: 2rem }
    h1 { margin: 0 0 .5rem; font-size: 1.5rem; line-height: 1.25 }
    p { margin: 0 }
    a { color: #1b2cc1 }
</style>
<main>
    <h1>${title}</h1>
    <p>${text}</p>
</main>
</html>
`,
        {
            status,
            headers: {
                ...ALWAYS,
                'content-type': 'text/html; charset=utf-8',
                'content-security-policy': "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'",
            },
        },
    );
