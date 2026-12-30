import { Icon } from '../icons';
import { count, taught } from './story';
import type { Taught as File } from './types';

/** Beside the approval of a change that tells every later agent something else. */
export function Taught({ files, open }: { files: File[]; open: (path: string) => (() => void) | null }) {
    if (files.length === 0) return null;
    return (
        <div className="mt-3 flex gap-3 rounded-lg bg-amber/15 p-3 text-sm ring-1 ring-amber/60">
            <Icon name="megaphone" className="mt-0.5 size-5" />
            <div className="min-w-0">
                <p className="font-medium">
                    This change touches {count(files.length, 'file')} that later agents work by
                </p>
                {taught(files).map((line) => (
                    <p key={line} className="mt-0.5">
                        {line}
                    </p>
                ))}
                <ul className="mt-2 flex flex-wrap gap-1.5">
                    {files.map(({ path }) => {
                        const go = open(path);
                        const look = 'rounded bg-white px-2 py-1 font-mono text-xs break-all ring-1 ring-rule';
                        return (
                            <li key={path}>
                                {go ? (
                                    <button type="button" onClick={go} className={`${look} text-sign hover:ring-sign`}>
                                        {path}
                                    </button>
                                ) : (
                                    <span className={look}>{path}</span>
                                )}
                            </li>
                        );
                    })}
                </ul>
            </div>
        </div>
    );
}
