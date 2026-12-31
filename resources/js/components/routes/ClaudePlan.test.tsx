import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test } from 'vite-plus/test';

import { ClaudePlan } from './ClaudePlan';

const note = (here: boolean, allowed: boolean) =>
    renderToStaticMarkup(<ClaudePlan here={here} allowed={allowed} />).replace(/<!-- -->/g, '');

test('whoever looks for their Claude Code among the models is told where it is chosen', () => {
    expect(note(true, true)).toContain('Your own Claude Code is ready.');
    expect(note(true, true)).toContain('href="/runs/create"');
    expect(note(true, false)).toContain('your rules don’t let it work');
    expect(note(true, false)).toContain('href="/accounts"');
    expect(note(false, true)).toContain('Install Claude Code on this computer');
    for (const page of [note(true, true), note(true, false), note(false, false)]) {
        expect(page).toContain('It needs nothing on this page.');
    }
});
