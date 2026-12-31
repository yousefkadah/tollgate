import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, expect, test } from 'vite-plus/test';

import { Logo } from '../logos';
import { introduce } from './known';
import { services } from './services';
import { calledBy, goesStraight } from './ways';

const crm = { name: 'Acme CRM', address: 'https://crm.example.com/mcp', logo: '/integrations/system-logo' };
const connected = (url: string) => calledBy({ provider: 'own_system', settings: { url } });
const logo = () => renderToStaticMarkup(<Logo service="own_system" name="Acme CRM" />);

afterEach(() => introduce(null));

test('a system with a name is a service like any other: one press goes there', () => {
    expect(goesStraight('own_system', 'back')).toBe(false);
    introduce(crm);
    expect(goesStraight('own_system', 'back')).toBe(true);
    expect(services.own_system.name).toBe('Acme CRM');
    expect(services.own_system.signIn?.needs).toContain('Tollgate shows your team the tasks you may see there');
    expect(connected(crm.address)).toBe('Acme CRM');
    // Connected before it had a name, and somewhere else.
    expect(connected('https://tasks.example.com/mcp')).toBe('tasks.example.com');
});

test('its own logo stands for it, and a sign of ours where it has none', () => {
    introduce(crm);
    expect(logo()).toContain('href="/integrations/system-logo"');
    introduce({ ...crm, logo: null });
    expect(logo()).not.toContain('<image');
    expect(services.own_system.name).toBe('Acme CRM');
    introduce(null);
    expect(services.own_system.name).toBe('Your own system');
});
