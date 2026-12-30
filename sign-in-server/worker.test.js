import { readFileSync } from 'node:fs';

import { afterEach, beforeEach, expect, test, vi } from 'vite-plus/test';

import worker from './worker.js';

const HERE = 'https://sign-in.tollgate.test';
const TOLLGATE = 'http://localhost:8000/integrations/callback/bitbucket.org';
const TOLLGATE_FOR_SLACK = 'http://localhost:8000/notifications/slack';
const VERIFIER = 'a-value-that-never-leaves-the-computer-of-the-person-0123456789';
/** What a service says about a problem can hold anything, also what it was sent. */
const ECHO = 'something-only-the-service-said';

const env = {
    BITBUCKET_ID: 'our-bitbucket-id',
    BITBUCKET_SECRET: 'our-bitbucket-secret-0123456789',
    SLACK_ID: 'our-slack-id',
    SLACK_SECRET: 'our-slack-secret-0123456789',
};

/** What was asked of the services, and what they answer next. */
let asked = [];
let answers = () => new Response(null, { status: 500 });

beforeEach(() => {
    vi.useFakeTimers({ toFake: ['Date'] });
    asked = [];
    vi.stubGlobal('fetch', async (address, { body, headers, ...how }) => {
        asked.push({ address: String(address), form: Object.fromEntries(body), headers, how });
        return answers(asked.length);
    });
});

afterEach(() => {
    vi.unstubAllGlobals();
    vi.useRealTimers();
});

const json = (status, body) => new Response(JSON.stringify(body), { status });

const bitbucketAllows = (number) =>
    json(200, {
        access_token: `access-${number}`,
        refresh_token: `refresh-${number}`,
        expires_in: 7200,
        scope: 'account repository:write pullrequest:write',
        token_type: 'bearer',
    });

const slackAllows = () =>
    json(200, {
        ok: true,
        app_id: 'A1',
        access_token: 'xoxb-the-token-of-the-app',
        token_type: 'bot',
        scope: 'incoming-webhook',
        bot_user_id: 'U1',
        team: { id: 'T1', name: 'Acme' },
        enterprise: null,
        authed_user: { id: 'U2' },
        incoming_webhook: {
            channel: '#deploys',
            channel_id: 'C1',
            configuration_url: 'https://acme.slack.com/services/B1',
            url: 'https://hooks.slack.com/services/T1/B1/the-address',
        },
    });

const get = (path) => worker.fetch(new Request(`${HERE}${path}`), env);

const post = (path, form, settings = env) =>
    worker.fetch(new Request(`${HERE}${path}`, { method: 'POST', body: new URLSearchParams(form) }), settings);

async function challengeOf(verifier) {
    const hash = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(verifier));
    return Buffer.from(hash).toString('base64url');
}

const queryOf = (response) => Object.fromEntries(new URL(response.headers.get('location')).searchParams);

/** Opens the page a Tollgate sends its person to. */
async function start(service, changes = {}) {
    const query = {
        client_id: 'tollgate',
        redirect_uri: service === 'slack' ? TOLLGATE_FOR_SLACK : TOLLGATE,
        response_type: 'code',
        state: 'the-state-of-their-tollgate',
        code_challenge: await challengeOf(VERIFIER),
        code_challenge_method: 'S256',
        ...changes,
    };
    return get(`/${service}/authorize?${new URLSearchParams(query)}`);
}

/** Has the person allow it at the service, which sends them back with its code. */
async function allow(service, changes = {}) {
    const { state } = queryOf(await start(service, changes));
    return get(`/${service}/back?${new URLSearchParams({ code: 'the-code-of-the-service', state })}`);
}

const exchange = (service, code, changes = {}) =>
    post(`/${service}/token`, {
        grant_type: 'authorization_code',
        client_id: 'tollgate',
        code,
        code_verifier: VERIFIER,
        redirect_uri: service === 'slack' ? TOLLGATE_FOR_SLACK : TOLLGATE,
        ...changes,
    });

test('a person goes to Bitbucket and comes back to their own Tollgate, connected', async () => {
    answers = bitbucketAllows;
    const there = await start('bitbucket');
    expect(there.status).toBe(302);
    expect(there.headers.get('location')).toMatch(/^https:\/\/bitbucket\.org\/site\/oauth2\/authorize\?/);
    const { state, ...sent } = queryOf(there);
    // Bitbucket asks also a person who allowed Tollgate before, or another program could get in unseen.
    expect(sent).toEqual({ client_id: env.BITBUCKET_ID, response_type: 'code', prompt: 'consent' });
    expect(state).not.toContain('the-state-of-their-tollgate');

    const back = await get(`/bitbucket/back?code=the-code-of-the-service&state=${state}`);
    expect(back.status).toBe(302);
    expect(back.headers.get('location').startsWith(`${TOLLGATE}?`)).toBe(true);
    const answer = queryOf(back);
    expect(Object.keys(answer).sort()).toEqual(['code', 'state']);
    expect(answer.state).toBe('the-state-of-their-tollgate');
    expect(asked).toEqual([]);

    const tokens = await exchange('bitbucket', answer.code);
    expect(tokens.status).toBe(200);
    expect(await tokens.json()).toEqual({
        access_token: 'access-1',
        refresh_token: 'refresh-1',
        expires_in: 7200,
        token_type: 'bearer',
    });
    const [question] = asked;
    expect(question.address).toBe('https://bitbucket.org/site/oauth2/access_token');
    expect(question.form).toEqual({ grant_type: 'authorization_code', code: 'the-code-of-the-service' });
    expect(question.headers.authorization).toBe(`Basic ${btoa(`${env.BITBUCKET_ID}:${env.BITBUCKET_SECRET}`)}`);
    // The secret goes to Bitbucket, and nowhere it might point on to.
    expect(question.how.redirect).toBe('manual');
});

test('of Slack a Tollgate gets the channel that was chosen, and not the token of the app', async () => {
    answers = slackAllows;
    const there = await start('slack');
    expect(there.headers.get('location')).toMatch(/^https:\/\/slack\.com\/oauth\/v2\/authorize\?/);
    const { state, ...sent } = queryOf(there);
    expect(sent).toEqual({ client_id: env.SLACK_ID, response_type: 'code', scope: 'incoming-webhook' });
    expect(state).toBeTruthy();

    const back = await allow('slack');
    expect(back.headers.get('location')).toMatch(/^http:\/\/localhost:8000\/notifications\/slack\?/);
    const chosen = await exchange('slack', queryOf(back).code);
    expect(chosen.status).toBe(200);
    expect(await chosen.json()).toEqual({
        incoming_webhook: { url: 'https://hooks.slack.com/services/T1/B1/the-address', channel: '#deploys' },
        team: { name: 'Acme' },
    });
    expect(asked[0].address).toBe('https://slack.com/api/oauth.v2.access');
    expect(asked[0].headers.authorization).toBe(`Basic ${btoa(`${env.SLACK_ID}:${env.SLACK_SECRET}`)}`);
});

test('people are sent back only to the Tollgate on their own computer', async () => {
    for (const own of [
        'http://localhost/integrations/callback/bitbucket.org',
        'http://localhost:3000/integrations/callback/bitbucket.org',
        'http://127.0.0.1:8000/integrations/callback/bitbucket.org',
    ]) {
        const back = await allow('bitbucket', { redirect_uri: own });
        expect(back.headers.get('location').startsWith(`${own}?`), own).toBe(true);
    }
    for (const elsewhere of [
        '',
        'https://tollgate.example.com/integrations/callback/bitbucket.org',
        'https://localhost:8000/integrations/callback/bitbucket.org',
        'http://192.168.1.5:8000/integrations/callback/bitbucket.org',
        'http://localhost.evil.test:8000/integrations/callback/bitbucket.org',
        'http://localhost:8000@evil.test/integrations/callback/bitbucket.org',
        'http://evil.test/http://localhost:8000/integrations/callback/bitbucket.org',
        'http://evil.test#http://localhost:8000/integrations/callback/bitbucket.org',
        'http://localhost:800000/integrations/callback/bitbucket.org',
        'http://localhost:8000\\@evil.test/integrations/callback/bitbucket.org',
        'http://LOCALHOST:8000/integrations/callback/bitbucket.org',
        'http://[::1]:8000/integrations/callback/bitbucket.org',
        // Something else on that computer.
        'http://localhost:8000/',
        'http://localhost:8000/integrations/callback/bitbucket.org/more',
        'http://localhost:8000/integrations/callback/bitbucket.org?to=https://evil.test',
        'http://localhost:8000/integrations/callback/bitbucket.org#',
        'http://localhost:8000/integrations/callback/bitbucket.org\n',
        'http://localhost:8000/integrations/callback/bitbucketxorg',
        'http://localhost:8000/integrations/callback/elsewhere/../bitbucket.org',
        // Where the answers of other servers go.
        TOLLGATE_FOR_SLACK,
        'http://localhost:8000/integrations/callback',
        'http://localhost:8000/integrations/callback/gitlab.example.com',
    ]) {
        const refused = await start('bitbucket', { redirect_uri: elsewhere });
        expect(refused.status, elsewhere).toBe(400);
        expect(refused.headers.get('location'), elsewhere).toBeNull();
        expect(await refused.text()).not.toContain('evil');
    }
    expect((await start('slack', { redirect_uri: TOLLGATE })).status).toBe(400);
});

test('a Tollgate has to say what proves that the answer is for it', async () => {
    for (const changes of [
        { code_challenge: '' },
        { code_challenge: 'too-short' },
        { code_challenge: `${await challengeOf(VERIFIER)}=` },
        { code_challenge_method: 'plain' },
        { code_challenge_method: '' },
        { response_type: 'token' },
        { state: '' },
        { state: 'x'.repeat(201) },
        { state: 'a state with\nmore' },
    ]) {
        const refused = await start('bitbucket', changes);
        expect(refused.status, JSON.stringify(changes)).toBe(400);
        expect(refused.headers.get('location')).toBeNull();
    }
});

test('a code is worth nothing without the value behind it, or at another address', async () => {
    answers = bitbucketAllows;
    const { code } = queryOf(await allow('bitbucket'));
    // Whoever reads the address can't find the service's own code in it.
    expect(Buffer.from(code, 'base64url').toString('latin1')).not.toContain('the-code-of-the-service');
    for (const changes of [
        { code_verifier: 'a-value-that-somebody-else-made-up-0123456789-0123456789' },
        { code_verifier: '' },
        { redirect_uri: 'http://localhost:9000/integrations/callback/bitbucket.org' },
        { redirect_uri: '' },
        { code: 'the-code-of-the-service' },
        { code: '' },
        { code: `${code.slice(0, -2)}${code.endsWith('AA') ? 'BB' : 'AA'}` },
        { code: code.slice(0, 20) },
    ]) {
        const refused = await exchange('bitbucket', code, changes);
        expect(refused.status, JSON.stringify(changes)).toBe(400);
        expect(await refused.json()).toEqual({ error: 'invalid_grant' });
    }
    expect(asked).toEqual([]);
    expect((await exchange('bitbucket', code)).status).toBe(200);
});

test('a code works for a minute, and a sign-in for an hour', async () => {
    answers = bitbucketAllows;
    const { state } = queryOf(await start('bitbucket'));
    vi.setSystemTime(Date.now() + 59 * 60_000);
    const back = await get(`/bitbucket/back?code=the-code-of-the-service&state=${state}`);
    expect(back.status).toBe(302);
    const { code } = queryOf(back);
    vi.setSystemTime(Date.now() + 59_000);
    expect((await exchange('bitbucket', code)).status).toBe(200);
    vi.setSystemTime(Date.now() + 2_000);
    expect((await exchange('bitbucket', code)).status).toBe(400);
    const late = await get(`/bitbucket/back?code=the-code-of-the-service&state=${state}`);
    expect(late.status).toBe(400);
    expect(late.headers.get('location')).toBeNull();
    expect(await late.text()).toContain('press Connect again');
});

test('what was sealed for one step or service opens at no other, nor after the secret changed', async () => {
    answers = bitbucketAllows;
    const { state } = queryOf(await start('bitbucket'));
    const { code } = queryOf(await allow('bitbucket'));
    expect((await exchange('bitbucket', state)).status).toBe(400);
    expect((await get(`/bitbucket/back?code=the-code-of-the-service&state=${code}`)).status).toBe(400);
    expect((await get(`/slack/back?code=the-code-of-the-service&state=${state}`)).status).toBe(400);
    expect((await exchange('slack', code, { redirect_uri: TOLLGATE })).status).toBe(400);
    for (const made of ['', 'made-up', '%', 'x'.repeat(5000)]) {
        const refused = await get(`/bitbucket/back?${new URLSearchParams({ code: 'any', state: made })}`);
        expect(refused.status, made).toBe(400);
        expect(refused.headers.get('location')).toBeNull();
    }
    const changed = { ...env, BITBUCKET_SECRET: 'another-secret-0123456789' };
    const form = { grant_type: 'authorization_code', code, code_verifier: VERIFIER, redirect_uri: TOLLGATE };
    expect((await post('/bitbucket/token', form, changed)).status).toBe(400);
    expect(asked).toEqual([]);
});

test('who says no at the service comes back with that, and with nothing the service said', async () => {
    const { state } = queryOf(await start('bitbucket'));
    const no = (error) =>
        get(`/bitbucket/back?${new URLSearchParams({ error, error_description: ECHO, state })}`).then(queryOf);
    expect(await no('access_denied')).toEqual({
        error: 'access_denied',
        state: 'the-state-of-their-tollgate',
    });
    expect(await no(ECHO)).toEqual({ error: 'server_error', state: 'the-state-of-their-tollgate' });
});

test('access that runs out is renewed with the secret', async () => {
    answers = bitbucketAllows;
    const renewed = await post('/bitbucket/token', {
        grant_type: 'refresh_token',
        client_id: 'tollgate',
        refresh_token: 'refresh-0',
        redirect_uri: TOLLGATE,
    });
    expect(renewed.status).toBe(200);
    expect(await renewed.json()).toEqual({
        access_token: 'access-1',
        refresh_token: 'refresh-1',
        expires_in: 7200,
        token_type: 'bearer',
    });
    expect(asked[0].form).toEqual({ grant_type: 'refresh_token', refresh_token: 'refresh-0' });
    expect(asked[0].headers.authorization).toBe(`Basic ${btoa(`${env.BITBUCKET_ID}:${env.BITBUCKET_SECRET}`)}`);
});

/** A Tollgate forgets a sign-in that was refused, so nothing else may look like that. */
test('only a sign-in that Bitbucket itself refuses has ended', async () => {
    const renew = () => post('/bitbucket/token', { grant_type: 'refresh_token', refresh_token: 'refresh-0' });
    for (const [status, error] of [
        [400, 'invalid_grant'],
        [401, 'invalid_grant'],
        [400, 'invalid_request'],
    ]) {
        answers = () => json(status, { error, error_description: ECHO });
        const ended = await renew();
        expect(ended.status, `${status} ${error}`).toBe(400);
        expect(await ended.json()).toEqual({ error: 'invalid_grant' });
    }
    for (const [what, answer] of [
        ['the secret of the app', () => json(401, { error: 'invalid_client', error_description: ECHO })],
        ['the app itself', () => json(400, { error: 'unauthorized_client', error_description: ECHO })],
        ['too many questions', () => json(429, { error: 'invalid_grant' })],
        ['a limit', () => json(429, { type: 'error', error: { message: ECHO } })],
        ['a fault there', () => json(503, { error: 'invalid_grant' })],
        ['a page instead of an answer', () => new Response(`<p>${ECHO}</p>`, { status: 200 })],
        ['nothing in the answer', () => json(200, { hello: ECHO })],
        ['an answer that is no object', () => json(200, null)],
        ['another address', () => new Response(null, { status: 302, headers: { location: 'https://evil.test' } })],
        [
            'silence',
            () => {
                throw new Error(ECHO);
            },
        ],
    ]) {
        answers = answer;
        const later = await renew();
        expect(later.status, what).toBe(502);
        expect(await later.json()).toEqual({ error: 'temporarily_unavailable' });
    }
});

test('a channel that Slack doesn’t give is refused, and Slack’s access is never renewed', async () => {
    const { code } = queryOf(await allow('slack'));
    answers = () => json(200, { ok: false, error: 'invalid_code' });
    expect(await (await exchange('slack', code)).json()).toEqual({ error: 'invalid_grant' });
    // Slack says so with a 200 too when the fault is its own.
    for (const error of ['bad_client_secret', 'internal_error', 'fatal_error', 'service_unavailable', 'ratelimited']) {
        answers = () => json(200, { ok: false, error });
        const later = await exchange('slack', code);
        expect(later.status, error).toBe(502);
        expect(await later.json()).toEqual({ error: 'temporarily_unavailable' });
    }
    const without = asked.length;
    for (const grant_type of ['refresh_token', 'client_credentials', 'password', '']) {
        const refused = await post('/slack/token', { grant_type, refresh_token: 'refresh-0' });
        expect(refused.status).toBe(400);
        expect(await refused.json()).toEqual({ error: 'unsupported_grant_type' });
    }
    const nothing = await post('/bitbucket/token', { grant_type: 'refresh_token' });
    expect(await nothing.json()).toEqual({ error: 'invalid_grant' });
    for (const [type, body] of [
        ['application/json', '{"grant_type":"refresh_token"}'],
        ['multipart/form-data; boundary=x', 'no form at all'],
        ['application/x-www-form-urlencoded', '%'],
    ]) {
        const request = new Request(`${HERE}/bitbucket/token`, {
            method: 'POST',
            body,
            headers: { 'content-type': type },
        });
        expect((await worker.fetch(request, env)).status, type).toBe(400);
    }
    expect(asked).toHaveLength(without);
});

test('a service that isn’t set up here is said to be, and asked nothing', async () => {
    const without = { ...env, SLACK_SECRET: undefined };
    const there = await worker.fetch(
        new Request(`${HERE}/slack/authorize?redirect_uri=${TOLLGATE_FOR_SLACK}`),
        without,
    );
    expect(there.status).toBe(404);
    expect(await there.text()).toContain('Slack');
    expect((await post('/slack/token', { grant_type: 'authorization_code' }, without)).status).toBe(404);
    for (const path of [
        '/github/authorize',
        '/__proto__/authorize',
        '/constructor/token',
        '/bitbucket',
        '/bitbucket/',
    ]) {
        expect((await get(path)).status, path).toBe(404);
    }
    for (const [method, path] of [
        ['POST', '/bitbucket/authorize'],
        ['POST', '/bitbucket/back'],
        ['GET', '/bitbucket/token'],
        ['PUT', '/bitbucket/token'],
        ['OPTIONS', '/bitbucket/token'],
    ]) {
        const refused = await worker.fetch(new Request(`${HERE}${path}`, { method }), env);
        expect(refused.status, `${method} ${path}`).toBe(404);
    }
    expect(asked).toEqual([]);
});

test('nothing is kept: not by a browser, not in a cookie, not in a log, and no other page may ask', async () => {
    const logged = ['log', 'info', 'warn', 'error', 'debug'].map((how) => vi.spyOn(console, how));
    answers = bitbucketAllows;
    const back = await allow('bitbucket');
    const said = [
        await get('/'),
        await start('bitbucket'),
        await start('bitbucket', { redirect_uri: 'https://evil.test' }),
        back,
        await exchange('bitbucket', queryOf(back).code),
        await exchange('bitbucket', 'made-up'),
        await get('/nothing'),
    ];
    for (const response of said) {
        expect(response.headers.get('cache-control')).toBe('no-store');
        expect(response.headers.get('referrer-policy')).toBe('no-referrer');
        expect(response.headers.get('set-cookie')).toBeNull();
        expect(response.headers.get('access-control-allow-origin')).toBeNull();
        expect(await response.text()).not.toMatch(/our-(bitbucket|slack)-secret/);
    }
    for (const log of logged) expect(log).not.toHaveBeenCalled();
});

test('Cloudflare keeps no log of it either, and gives it one address', () => {
    const settings = readFileSync(new URL('wrangler.jsonc', import.meta.url), 'utf8');
    expect(settings).toMatch(/^ {4}"observability": \{ "enabled": false \},$/m);
    expect(settings).toMatch(/^ {4}"preview_urls": false,$/m);
    // The address begins with this name, and every release of Tollgate keeps the one it came with.
    const tollgate = readFileSync(new URL('../src/integrations/secret_app.rs', import.meta.url), 'utf8');
    const [, name] = /^const SERVER: &str = "https:\/\/([a-z-]+)\.[a-z.-]+";$/m.exec(tollgate);
    expect(settings).toContain(`"name": "${name}",`);
});

test('its own page says what it is', async () => {
    const page = await get('/');
    expect(page.status).toBe(200);
    expect(page.headers.get('content-type')).toBe('text/html; charset=utf-8');
    expect(page.headers.get('content-security-policy')).toContain("default-src 'none'");
    const text = await page.text();
    expect(text).toContain('Tollgate');
    expect(text).toContain('https://github.com/yousefkadah/tollgate');
});
