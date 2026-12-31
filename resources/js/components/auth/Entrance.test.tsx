import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test } from 'vite-plus/test';

import Setup from '../../pages/auth/Setup';
import { onPage } from '../onPage';
import { NewPassword, TextField } from './Entrance';

const eye = (page: string) => page.match(/<button[^>]*>/g) ?? [];

test('a password is hidden until its owner asks to see it', () => {
    const page = renderToStaticMarkup(<TextField name="password" label="Password" type="password" />);
    expect(page).toMatch(/<input[^>]*type="password"/);
    const [button, ...others] = eye(page);
    // It must not send the form, and says which field it is for.
    expect(button).toMatch(/type="button"/);
    expect(button).toMatch(/aria-label="Show password"/);
    expect(button).toMatch(/aria-controls="password"/);
    expect(others).toEqual([]);
    // Shown it is a text like any other, and a browser may send those away to look for mistakes.
    expect(page).toMatch(/spellCheck="false"/i);
});

test('each of the two fields for a new password has its own eye, and no other field has one', () => {
    expect(eye(renderToStaticMarkup(<NewPassword />))).toHaveLength(2);
    expect(eye(renderToStaticMarkup(<TextField name="email" label="Email" type="email" />))).toEqual([]);
});

test('whoever makes the first account can see the password they choose', () => {
    const page = onPage(<Setup />, { url: '/setup' });
    expect(page.match(/aria-label="Show password"/g)).toHaveLength(2);
});
