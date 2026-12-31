import type { ComponentProps } from 'react';
import { expect, test } from 'vite-plus/test';

import GitHub from '../../pages/People/GitHub';
import Microsoft from '../../pages/People/Microsoft';
import Login from '../../pages/auth/Login';
import Welcome from '../../pages/auth/Welcome';
import { onPage } from '../onPage';
import AskedApp, { type AskedFor } from './AskedApp';
import Arrivals, { type Arrival } from './Arrivals';
import OwnDoor from './OwnDoor';
import type { Door, Way } from './door';
import type { May, Role } from './roles';

const address = 'http://localhost:8000/auth/microsoft/callback';
const asked: AskedFor = {
    id: 1,
    door: 'microsoft',
    named: 'acme.com',
    company: 'c',
    app_id: 'a-1',
    page: null,
    instead_of: null,
    tried: false,
    asked_by: 'Ada',
    yours: true,
    may_approve: false,
    stale: false,
    works_with: [],
    stamp: 'c/a-1',
};
const nobody = { back_to_password: [], out: [] };
const on = { id: 1, named: 'acme.com', app_id: 'a-1', page: null, comes_in: nobody };
const none: Way = {
    door: 'microsoft',
    organization: { id: 1, name: 'Acme' },
    on: null,
    asked: null,
    second_person: false,
    in_settings: false,
    elsewhere: false,
    hours: 12,
    account: { yours: false, proven: null, refused: null },
};
const here = (url: string) => ({ url, auth: { user: null }, helper: null, guide: null });
const setup = (way: Partial<Way> = {}, props: Partial<ComponentProps<typeof Microsoft>> = {}) =>
    onPage(<Microsoft way={{ ...none, ...way }} address={address} reachable {...props} />, here('/people/microsoft'));

test('the way there shows what to copy, and the try only once there is something to try', () => {
    const start = setup();
    expect(start).toContain(address);
    expect(start).toContain('Single tenant only');
    expect(start).not.toContain('from=setup');

    const ready = setup({ asked });
    expect(ready).toContain('href="/you/microsoft?from=setup"');
    expect(ready).toContain('acme.com, a-1');
    expect(ready).not.toContain('Single tenant only');
    expect(ready).not.toContain('A second person agrees');
});

test('where several people work, someone else reads which app it is before they agree', () => {
    expect(setup({ asked, second_person: true })).toContain('A second person agrees');
    const mine = setup({ asked: { ...asked, tried: true }, second_person: true });
    expect(mine).not.toContain('from=setup');
    expect(mine).toContain('Someone else who approves rules has to agree');
    expect(mine).toContain('Take it back');

    const theirs = onPage(<AskedApp asked={{ ...asked, tried: true, yours: false, may_approve: true }} />);
    expect(theirs).toContain('a-1');
    expect(theirs).toContain('Open Owners');
    expect(theirs).toContain('Turn it down');
});

test('another app is tried while the one before stays in use', () => {
    const page = setup({ on, asked: { ...asked, app_id: 'a-2' } });
    expect(page).toContain('It is on');
    expect(page).toContain('a-2');
    expect(page).toContain('from=setup');
});

test('an address Microsoft doesn’t take is said before anyone registers it', () => {
    const page = setup({}, { address: 'http://tollgate.test/auth/microsoft/callback', reachable: false });
    expect(page).toContain('http://tollgate.test</span>. Give it an https');
    expect(setup()).not.toContain('Give it an https');
});

const github = (way: Partial<Way> = {}, props: Partial<ComponentProps<typeof GitHub>> = {}) =>
    onPage(
        <GitHub
            way={{ ...none, door: 'github', ...way }}
            suggested="acme"
            install={null}
            moved={false}
            origin="http://localhost:8000"
            {...props}
        />,
        here('/people/github'),
    );
const install = 'https://github.com/apps/tollgate-sign-in-x/installations/new';
const made: AskedFor = { ...asked, door: 'github', named: 'acme', page: 'https://github.com/apps/tollgate-sign-in-x' };

test('GitHub makes the app, so there is one name to check and nothing to copy', () => {
    const start = github();
    expect(start).toContain('value="acme"');
    for (const press of ['Create GitHub App', 'Install', 'Authorize']) expect(start).toContain(press);
    expect(start).not.toContain('Client ID');
    expect(start).not.toContain('from=setup');

    const ready = github({ asked: made }, { install });
    expect(ready).toContain(`href="${install}"`);
    expect(ready).toContain('href="/you/github?from=setup"');
    expect(ready).not.toContain('value="acme"');
});

test('a second person finds the app and its owners at GitHub', () => {
    const theirs = onPage(<AskedApp asked={{ ...made, tried: true, yours: false, may_approve: true }} />);
    expect(theirs).toContain('href="https://github.com/apps/tollgate-sign-in-x"');
    expect(theirs).toContain('https://github.com/orgs/acme/people');
    expect(theirs).not.toContain('Microsoft');
});

test('an organization other than the one the repositories come from is pointed out', () => {
    const waits = { ...made, tried: true, yours: false, may_approve: true };
    expect(onPage(<AskedApp asked={waits} />)).not.toContain('Your repositories come from');
    const other = onPage(<AskedApp asked={{ ...waits, works_with: ['initech', 'initrode'] }} />);
    expect(other).toContain('Your repositories come from initech and initrode, not from acme');
});

test('an app whose asker is gone says that it has to be asked for again', () => {
    const page = onPage(<AskedApp asked={{ ...made, tried: true, yours: false, stale: true }} />);
    expect(page).toContain('Ada isn’t in charge here anymore');
    expect(page).toContain('Turn it down');
    expect(page).not.toContain('Agree');
});

test('an app GitHub made for another address is said, before and after it is on', () => {
    expect(github({ asked: made }, { moved: true })).toContain('made this app for another address');
    expect(github({ on }, { moved: true })).toContain('made this app for another address');
    expect(github({ on })).not.toContain('made this app for another address');
});

test('where another way in is on, there is nothing to set up', () => {
    for (const props of [{ in_settings: true }, { elsewhere: true }]) {
        expect(setup(props)).not.toContain('Application (client) ID');
        expect(github(props)).not.toContain('Go to GitHub');
    }
});

test('once it is on, whoever set it up can make it their own way in', () => {
    expect(setup({ on })).toContain('Connect my Microsoft account');
    expect(setup({ on })).toContain('works only on your own computer');
    const shown = setup({
        on,
        account: { yours: false, proven: { name: 'Ada', email: 'ada@acme.com', login: null }, refused: null },
    });
    expect(shown).toContain('ada@acme.com');
    expect(shown).toContain('name="current_password"');
});

test('someone who may not connect reads why instead of a button', () => {
    const page = onPage(
        <OwnDoor door="github" account={{ yours: false, proven: null, refused: 'You belong elsewhere.' }} />,
    );
    expect(page).toContain('You belong elsewhere.');
    expect(page).not.toContain('<a');
});

test('the login page offers what is on, and leads with it', () => {
    const login = (doors: Door[], passwords: boolean) =>
        onPage(<Login sso={false} doors={doors} passwords={passwords} fresh={false} program="./tollgate" />);
    expect(login([], true)).not.toContain('/auth/microsoft/redirect');
    const both = login(['microsoft', 'github'], true);
    expect(both.indexOf('/auth/microsoft/redirect')).toBeLessThan(both.indexOf('name="password"'));
    expect(both.indexOf('/auth/github/redirect')).toBeLessThan(both.indexOf('name="password"'));
    expect(both).toContain('or with a password');
    expect(login(['github'], false)).not.toContain('name="password"');
});

const may = (role: Role) => ({ role }) as May;
const arrival: Arrival = {
    id: 4,
    door: 'microsoft',
    name: 'Grace',
    email: 'grace@acme.com',
    login: null,
    guest: false,
    seen: '2026-12-31T10:00:00Z',
    turned_away: false,
};

test('someone from another company is shown as that, and someone turned away can still get a role', () => {
    const list = (one: Partial<Arrival>) =>
        onPage(<Arrivals arrivals={[{ ...arrival, ...one }]} roles={[may('engineer')]} second={[]} />);
    expect(list({})).not.toContain('From another company');
    expect(list({ guest: true })).toContain('From another company');
    const away = list({ turned_away: true });
    expect(away).toContain('Give a role after all');
    expect(away).not.toContain('Turn away');
});

test('the page where someone waits says what they wait for', () => {
    const welcome = (props: Partial<ComponentProps<typeof Welcome>>) =>
        onPage(
            <Welcome
                state="waits"
                organization="Acme"
                door="microsoft"
                person={{ name: 'Grace', email: 'grace@acme.com', login: null }}
                in_charge={['Ada', 'Lin']}
                code_from={null}
                may={null}
                {...props}
            />,
            { url: '/welcome' },
        );
    expect(welcome({})).toContain('Ada or Lin can give you one');
    expect(welcome({ in_charge: [] })).toContain('Whoever is in charge at Acme');
    expect(welcome({ state: 'code', code_from: 'Lin', may: may('rule_approver') })).toContain(
        'Lin agreed that you join as a rule approver',
    );
    expect(welcome({ state: 'in' })).toContain('Open Tollgate');
    expect(welcome({ state: 'turned_away' })).not.toContain('<form');
    expect(welcome({})).toContain('href="/auth/microsoft/redirect?other=true"');
    const fromGitHub = welcome({ door: 'github', person: { name: 'Lin', email: 'lin@acme.com', login: 'lin-l' } });
    expect(fromGitHub).toContain('@lin-l, lin@acme.com');
    expect(fromGitHub).toContain('GitHub knows you');
});
