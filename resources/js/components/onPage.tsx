import { App } from '@inertiajs/react';
import type { ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';

import type { ListedProject, SharedProps } from '../types';

/** A project as every page lists it, for a test. */
export const listedProject = (id: number, name: string, said: Partial<ListedProject> = {}): ListedProject => ({
    id,
    name,
    organization_id: 1,
    organization: 'Acme',
    team: null,
    code_host: 'local',
    removed: false,
    waiting: 0,
    more: false,
    running: 0,
    ...said,
});

/** What `part` of a page looks like at `url`, for a test: it may read what every page is told. */
export function onPage(
    part: ReactNode,
    { url = '/', projects = [], ...props }: { url?: string; projects?: ListedProject[] } & Partial<SharedProps> = {},
): string {
    const told = { errors: {}, choice: { id: null, missing: false, projects }, ...props };
    return renderToStaticMarkup(
        <App
            initialPage={
                { component: 'Test', props: told, url, version: null, flash: {}, rememberedState: {} } as never
            }
            initialComponent={(() => part) as never}
            resolveComponent={(() => () => part) as never}
        />,
    ).replace(/<!-- -->/g, '');
}
