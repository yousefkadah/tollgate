import { router } from '@inertiajs/react';
import { useEffect, useSyncExternalStore } from 'react';

import type { RuleDocument } from '../../types';
import type { EventKey } from '../events';

/** What each form gets filled in. The server decides which of these there may be. */
export interface DraftFields {
    integration: { provider: string; url?: string; email?: string; organization?: string };
    project: {
        host: string;
        folder?: string;
        repo?: string;
        name?: string;
        branch?: string;
        check?: string;
        protected?: string;
        image?: string;
    };
    route: {
        name: string;
        provider: string;
        model: string;
        base_url: string;
        max_data_class: string;
        credential: string;
    };
    rules: { rule_set: number; name: string; based_on?: number; document: RuleDocument };
    channel: { kind: string; name?: string; team?: string; events?: EventKey[] };
    run: { project_id: number; task: string; mode: string };
    page: Record<string, never>;
}

export type DraftForm = keyof DraftFields;

export type Draft = {
    [Name in DraftForm]: {
        form: Name;
        href: string;
        organization_id: number;
        fields: DraftFields[Name];
        /** The rules in force, on a draft of rules. */
        before?: RuleDocument;
    };
}[DraftForm];

export interface HelperMessage {
    id: number;
    from_person: boolean;
    text: string;
    draft: Draft | null;
    /** Why Tollgate held a form back. */
    refused: string | null;
}

interface State {
    /** Whose conversation this is. */
    user: number | null;
    open: boolean;
    loaded: boolean;
    messages: HelperMessage[];
    /** Why the helper can't answer now. */
    problem: string | null;
    /** The question being answered. */
    asking: string | null;
    error: string | null;
    /** What the person is writing. */
    text: string;
    /** The form to open filled in, and whether its page has shown it yet. */
    draft: Draft | null;
    shown: boolean;
}

const OPEN = 'tollgate-helper';

const empty: State = {
    user: null,
    open: false,
    loaded: false,
    messages: [],
    problem: null,
    asking: null,
    error: null,
    text: '',
    draft: null,
    shown: false,
};

/*
 * Every page draws its own frame, so what the helper is doing lives here: a question goes on being
 * answered, and the conversation stays, while the person moves between pages.
 */
let state = empty;
const listeners = new Set<() => void>();

function set(changes: Partial<State>) {
    state = { ...state, ...changes };
    listeners.forEach((listener) => listener());
}

function subscribe(listener: () => void) {
    listeners.add(listener);
    return () => listeners.delete(listener);
}

export function useHelper(): State {
    return useSyncExternalStore(
        subscribe,
        () => state,
        () => empty,
    );
}

/** Asks this server, as Inertia does: with the session, and the token that proves the page is ours. */
async function call(method: string, body?: unknown): Promise<Record<string, unknown>> {
    const token = /(?:^|; )XSRF-TOKEN=([^;]*)/.exec(document.cookie)?.[1] ?? '';
    const response = await fetch('/helper/messages', {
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
    if (response.status === 429) throw new Error('That was a lot of questions at once. Wait a minute.');
    if (response.status === 401 || response.status === 419) throw new Error('Your session ended. Load the page again.');
    throw new Error(typeof answer.message === 'string' ? answer.message : 'The helper could not answer. Ask again.');
}

const words = (error: unknown) =>
    error instanceof TypeError ? 'Tollgate could not be reached.' : error instanceof Error ? error.message : '';

/** Starts with the conversation of whoever is logged in, and forgets anyone else's. */
export function beginAs(user: number) {
    if (state.user === user) return;
    set({ ...empty, user, open: window.sessionStorage.getItem(OPEN) === 'open' });
}

export function setOpen(open: boolean) {
    window.sessionStorage.setItem(OPEN, open ? 'open' : 'closed');
    set({ open });
}

export const setText = (text: string) => set({ text });

/** Reads the conversation, and whether the helper can answer. */
export async function load() {
    const user = state.user;
    try {
        const answer = await call('GET');
        if (state.user !== user) return;
        set({
            loaded: true,
            problem: (answer.problem as string | null) ?? null,
            // An answer that arrives meanwhile adds to the conversation itself.
            ...(state.asking ? {} : { messages: answer.messages as HelperMessage[] }),
        });
    } catch (error) {
        if (state.user === user) set({ loaded: true, error: words(error) });
    }
}

export async function ask(text: string, page: string, errors: Record<string, string>) {
    const question = text.trim();
    if (!question || state.asking) return;
    const user = state.user;
    set({ asking: question, error: null, text: '' });
    try {
        const answer = await call('POST', { text: question, page, errors });
        if (state.user !== user) return;
        set({ asking: null, messages: [...state.messages, ...(answer.messages as HelperMessage[])] });
    } catch (error) {
        // The question isn't kept, so it goes back to be asked again.
        if (state.user === user) set({ asking: null, error: words(error), text: state.text || question });
    }
}

export async function startOver() {
    try {
        const answer = await call('DELETE');
        set({ messages: [], error: null, problem: (answer.problem as string | null) ?? null });
    } catch (error) {
        set({ error: words(error) });
    }
}

/** Below this the panel covers the page, so it makes way for the form. */
const DOCKED = '(min-width: 64rem)';

/** Opens the draft's page with its form filled in. Nothing is sent. */
export function openDraft(draft: Draft) {
    set({ draft: draft.form === 'page' ? null : draft, shown: false });
    if (!window.matchMedia(DOCKED).matches) setOpen(false);
    const folder = draft.form === 'project' ? draft.fields.folder : undefined;
    // The note above the form brings itself into view, so the page may not scroll back to its top.
    router.visit(draft.href, { data: folder ? { folder } : {}, preserveScroll: draft.form !== 'page' });
}

/** Empties the form again. */
export function dropDraft() {
    set({ draft: null });
    router.visit(window.location.pathname + window.location.search, { preserveScroll: true });
}

/** Forgets a draft once its page showed it and the person sent it or went on to another page. */
export function leaveDraft(path: string) {
    if (state.draft && state.shown && !path.startsWith(state.draft.href.split('?')[0])) set({ draft: null });
}

/** The draft for this page's form, if the person just opened one. */
export function useDraft<Name extends DraftForm>(form: Name): Extract<Draft, { form: Name }> | null {
    const { draft } = useHelper();
    const own = draft?.form === form ? (draft as Extract<Draft, { form: Name }>) : null;
    useEffect(() => {
        if (own) set({ shown: true });
    }, [own]);
    return own;
}

/** Forgets the draft when its form was saved. */
export const draftSent = () => {
    if (state.draft) set({ draft: null });
};
