import type { ComponentProps } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, expect, test, vi } from 'vite-plus/test';

import AddChannel from './AddChannel';
import AddressTile from './AddressTile';
import type { EventInfo } from './kinds';
import { savedOnTheWay, useSlack } from './slack';

afterEach(() => void vi.unstubAllGlobals());

const plain = (page: string) => page.replace(/<!-- -->/g, '');

const tile = (given: Partial<ComponentProps<typeof AddressTile>>) =>
    plain(
        renderToStaticMarkup(
            <AddressTile
                medium="slack"
                saved={null}
                value=""
                forget={false}
                onValue={() => {}}
                onForget={() => {}}
                onePress="relayed"
                connect={() => {}}
                {...given}
            />,
        ),
    );

const events: EventInfo[] = [{ key: 'run.failed', label: 'Your run failed', detail: '', private: false }];
const adds = (onePress: ComponentProps<typeof AddChannel>['onePress']) =>
    plain(
        renderToStaticMarkup(
            <AddChannel
                events={events}
                organizations={[{ id: 1, name: 'Acme', canManage: true, teams: [] }]}
                onePress={onePress}
                saveFirst={() => Promise.resolve()}
            />,
        ),
    );

test('a press connects Slack, and there is no address to paste', () => {
    const page = tile({});
    expect(page).toMatch(/<button[^>]*>Connect</);
    expect(page).not.toContain('<input');
    expect(page).toContain('Paste an address instead');
    // It says what passes through a server that isn't theirs, and only where that is so.
    expect(page).toContain('Tollgate’s sign-in server passes the channel’s address on and doesn’t keep it.');
    expect(tile({ onePress: 'back' })).not.toContain('sign-in server');
});

test('where Slack can’t send people back, they paste an address as before', () => {
    for (const page of [tile({ onePress: null }), tile({ medium: 'teams', onePress: undefined, connect: undefined })]) {
        expect(page).toContain('type="password"');
        expect(page).not.toMatch(/<button[^>]*>Connect</);
        expect(page).not.toContain('Paste an address instead');
    }
    const saved = tile({ onePress: null, saved: 'hooks.slack.com …et01' });
    expect(saved).toContain('>Replace<');
    expect(saved).not.toContain('<input');
});

test('a connected channel is named, and can be changed or removed', () => {
    const page = tile({ saved: '#deploys in Acme' });
    expect(page).toContain('#deploys in Acme');
    expect(page).toContain('Choose another channel');
    expect(page).toContain('>Remove<');
    expect(page).not.toMatch(/<button[^>]*>Connect</);
    const forgotten = tile({ saved: '#deploys in Acme', forget: true });
    expect(forgotten).toContain('Removed when you save');
    expect(forgotten).not.toContain('Choose another channel');
    expect(forgotten).not.toMatch(/<button[^>]*>Connect</);
});

test('a channel to share is chosen at Slack too, and needs no name', () => {
    const page = adds('relayed');
    expect(page).toContain('Continue on Slack');
    expect(page).toContain('Left empty, it gets the channel’s own name.');
    expect(page).not.toContain('channel_url');
    expect(page).toContain('Tollgate’s sign-in server');
    expect(adds('back')).not.toContain('sign-in server');
    const pasted = adds(null);
    expect(pasted).toContain('channel_url');
    expect(pasted).toContain('Add channel');
    expect(pasted).not.toContain('Continue on Slack');
});

test('what someone changed is saved before they leave for Slack, and what they want removed waits for Save', () => {
    const changed = {
        email: ['run.failed'],
        teams: [],
        teams_webhook: 'https://example.api.powerplatform.com/x',
        forget_slack: true,
        forget_teams: true,
    };
    expect(savedOnTheWay(changed)).toEqual({ ...changed, forget_slack: false, forget_teams: false });
});

test('nobody leaves for Slack with changes that couldn’t be saved', async () => {
    const took: string[] = [];
    vi.stubGlobal('document', { cookie: '' });
    const browser = Object.assign(new EventTarget(), {
        location: {
            assign: (url: string) => {
                took.push(url);
                browser.dispatchEvent(new Event('pagehide'));
            },
        },
    });
    vi.stubGlobal('window', browser);
    vi.stubGlobal('fetch', (path: string) => {
        took.push(path);
        return Promise.resolve(Response.json({ url: 'https://slack.com/oauth/v2/authorize' }));
    });
    const press = async (saveFirst: () => Promise<void>) => {
        let slack: ReturnType<typeof useSlack> | undefined;
        const Page = () => {
            slack = useSlack(saveFirst);
            return null;
        };
        renderToStaticMarkup(<Page />);
        await slack?.choose();
        return took.splice(0);
    };
    const save = () => {
        took.push('saved');
        return Promise.resolve();
    };
    expect(await press(save)).toEqual(['saved', '/notifications/slack', 'https://slack.com/oauth/v2/authorize']);
    expect(await press(() => Promise.reject(new Error('Not saved.')))).toEqual([]);
});
