import type { ComponentProps } from 'react';
import { expect, test } from 'vite-plus/test';

import Setup from '../../pages/People/Microsoft';
import Login from '../../pages/auth/Login';
import Welcome from '../../pages/auth/Welcome';
import { onPage } from '../onPage';
import Arrivals, { type Arrival } from './Arrivals';
import OwnMicrosoft from './OwnMicrosoft';
import type { May, Role } from './roles';

const address = 'http://localhost:8000/auth/microsoft/callback';
const found = { id: 1, domain: 'acme.com', company: 'c', app_id: 'a-1', works: false };
const setup = (props: Partial<ComponentProps<typeof Setup>> = {}) =>
    onPage(
        <Setup
            organization={{ id: 1, name: 'Acme' }}
            setup={null}
            address={address}
            reachable
            in_settings={false}
            elsewhere={false}
            hours={12}
            proven={null}
            connected={false}
            cannot_connect={null}
            comes_in={null}
            {...props}
        />,
        { url: '/people/microsoft', auth: { user: null }, helper: null, guide: null },
    );

test('the way there shows what to copy, and the try only once there is something to try', () => {
    const start = setup();
    expect(start).toContain(address);
    expect(start).toContain('Single tenant only');
    expect(start).not.toContain('from=setup');

    const ready = setup({ setup: found });
    expect(ready).toContain('href="/you/microsoft?from=setup"');
    expect(ready).toContain('acme.com, a-1');
    expect(ready).not.toContain('Single tenant only');
});

test('an address Microsoft doesn’t take is said before anyone registers it', () => {
    const page = setup({ address: 'http://tollgate.test/auth/microsoft/callback', reachable: false });
    expect(page).toContain('http://tollgate.test</span>. Give it an https');
    expect(setup()).not.toContain('Give it an https');
});

test('where another way in is on, there is nothing to set up', () => {
    for (const props of [{ in_settings: true }, { elsewhere: true }]) {
        expect(setup(props)).not.toContain('Application (client) ID');
    }
});

test('once it is on, whoever set it up can make it their own way in', () => {
    const works = { setup: { ...found, works: true }, comes_in: { back_to_password: [], out: [] } };
    expect(setup(works)).toContain('Connect my Microsoft account');
    expect(setup(works)).toContain('works only on your own computer');
    const shown = setup({ ...works, proven: { name: 'Ada', email: 'ada@acme.com' } });
    expect(shown).toContain('ada@acme.com');
    expect(shown).toContain('name="current_password"');
});

test('someone who may not connect reads why instead of a button', () => {
    const page = onPage(<OwnMicrosoft account={{ yours: false, proven: null, refused: 'You belong elsewhere.' }} />);
    expect(page).toContain('You belong elsewhere.');
    expect(page).not.toContain('<a');
});

test('the login page offers what is on, and leads with Microsoft', () => {
    const login = (microsoft: boolean, passwords: boolean) =>
        onPage(<Login sso={false} microsoft={microsoft} passwords={passwords} fresh={false} program="./tollgate" />);
    expect(login(false, true)).not.toContain('/auth/microsoft/redirect');
    const both = login(true, true);
    expect(both.indexOf('/auth/microsoft/redirect')).toBeLessThan(both.indexOf('name="password"'));
    expect(both).toContain('or with a password');
    expect(login(true, false)).not.toContain('name="password"');
});

const may = (role: Role) => ({ role }) as May;
const arrival: Arrival = {
    id: 4,
    name: 'Grace',
    email: 'grace@acme.com',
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
                person={{ name: 'Grace', email: 'grace@acme.com' }}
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
});
