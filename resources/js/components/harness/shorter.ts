import type { DiffFile } from '../changes/patch';
import { OWN_COMPUTER } from '../rules/summary';
import type { Hindered, Shortened, Way } from './types';

/**
 * The change of a run that shortened a file, as someone reads it: the new text by itself, and the
 * old one last, since it was only moved. Nothing is left out of a change that lost some of it.
 */
export function asRead(files: DiffFile[], made: Shortened | null): DiffFile[] {
    if (!made?.kept_whole) return files;
    const read = files.map((file) => {
        if (file.path === made.kept)
            return { ...file, notes: [...file.notes, `The old text of ${made.path}, moved here word for word`] };
        if (file.path !== made.path) return file;
        const hunks = file.hunks.map((hunk) => ({
            ...hunk,
            lines: hunk.lines.filter((line) => line.op !== '-'),
        }));
        const notes = [...file.notes, `The new text alone. The old one is in ${made.kept}, word for word.`];
        return { ...file, hunks, notes };
    });
    return read.sort((a, b) => Number(a.path === made.kept) - Number(b.path === made.kept));
}

/** Where a run that shortens `path` is started, with the agent that `way` stands for. */
export function shortening(project: number, path: string, { key }: Way): string {
    const agent = key === 'page' || key === 'terminal' ? OWN_COMPUTER : key;
    return `/runs/create?${new URLSearchParams({ project_id: String(project), shorten: path, agent })}`;
}

/** Why no run can shorten `path`, and what helps. */
export function whyNot(path: string, { path: about, why }: Hindered): string {
    switch (why) {
        case 'link':
            return `${path} only points to another file. Shorten that one.`;
        case 'taken':
            return `Its old text would go into ${about}, and there is already a file of that name. Rename that one first.`;
        case 'closed':
            return `The rules close ${about} to agents, so a person has to shorten it.`;
    }
}
