import { router } from '@inertiajs/react';
import { useEffect, useSyncExternalStore } from 'react';

import type { RuleDocument } from '../../types';
import { send, words } from '../api';
import type { EventKey } from '../events';
import type { Skill } from '../projects/Prepare';
import type { Ask } from './asks';

/** What each form gets filled in. The server decides which of these there may be. */
export interface DraftFields {
    integration: { provider: string; url?: string; email?: string; organization?: string };
    project: {
        host: string;
        /** Whose account on that host, where it has several. */
        account?: string;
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
    run: { project_id: number; task: string; mode: string; team?: boolean; tests_first?: boolean };
    send_back: { run: number; notes: string };
    lesson: { project_id: number; text: string; path?: string };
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
    /** Whether their own Claude Code handed it in. */
    by_claude_code: boolean;
    text: string;
    draft: Draft | null;
    /** Why Tollgate held a form back. */
    refused: string | null;
}

/** The person's own Claude Code: whether it can help, and what it is reading for them now. */
export interface ClaudeCode {
    skill: Skill;
    reading: string | null;
}

interface State {
    /** Whose conversation this is. */
    user: number | null;
    open: boolean;
    loaded: boolean;
    messages: HelperMessage[];
    /** Why the helper can't answer now. */
    problem: string | null;
    /** `null` where their own Claude Code can't help, such as in a team. */
    claude: ClaudeCode | null;
    /** What to ask Claude Code, once a question was picked for it, and whether its command was copied. */
    question: string | null;
    copied: boolean;
    /** How many of its answers came while the panel was closed. */
    unread: number;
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
    claude: null,
    question: null,
    copied: false,
    unread: 0,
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

const call = (method: string, body?: unknown) =>
    send(method, '/helper/messages', 'The helper could not answer. Ask again.', body);

/** Starts with the conversation of whoever is logged in, and forgets anyone else's. */
export function beginAs(user: number) {
    if (state.user === user) return;
    set({ ...empty, user, open: window.sessionStorage.getItem(OPEN) === 'open' });
}

export function setOpen(open: boolean) {
    window.sessionStorage.setItem(OPEN, open ? 'open' : 'closed');
    set({ open, ...(open && { unread: 0 }) });
}

export const setText = (text: string) => set({ text });

/** Reads the conversation, and who can answer. `again` is a look nobody asked for, which fails quietly. */
export async function load(again = false) {
    const user = state.user;
    try {
        const answer = await call('GET');
        if (state.user !== user) return;
        const messages = answer.messages as HelperMessage[];
        const known = new Set(state.messages.map((message) => message.id));
        const arrived = again ? messages.filter((message) => message.by_claude_code && !known.has(message.id)) : [];
        set({
            loaded: true,
            problem: (answer.problem as string | null) ?? null,
            claude: (answer.claude as ClaudeCode | null) ?? null,
            // An answer that arrives meanwhile adds to the conversation itself.
            ...(state.asking ? {} : { messages }),
            ...(arrived.length > 0 && {
                question: null,
                copied: false,
                unread: state.open ? 0 : state.unread + arrived.length,
            }),
        });
    } catch (error) {
        if (state.user === user && !again) set({ loaded: true, error: words(error) });
    }
}

/** Picks a question for Claude Code. An empty one leaves the words to the person. */
export const pick = (question: string | null) => set({ question, copied: false });

export const setCopied = () => set({ copied: true });

/** Asks one of a page's own questions: the chat where it can know the answer, and else Claude Code. */
export async function askThis(what: Ask, page: string, errors: Record<string, string>) {
    setOpen(true);
    if (!state.loaded) await load();
    if (!state.problem && !what.reads) return ask(what.says, page, errors);
    if (state.claude) pick(what.typed ?? what.says);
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
        set({
            messages: [],
            error: null,
            question: null,
            copied: false,
            problem: (answer.problem as string | null) ?? null,
        });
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
    // Tollgate looks inside what the draft names right away.
    const named = draft.form === 'project' ? draft.fields : undefined;
    const data = named?.folder
        ? { folder: named.folder }
        : named?.host === 'github' && named.repo
          ? { host: 'github', repository: named.repo }
          : {};
    // The note above the form brings itself into view, so the page may not scroll back to its top.
    router.visit(draft.href, { data, preserveScroll: draft.form !== 'page' });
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
