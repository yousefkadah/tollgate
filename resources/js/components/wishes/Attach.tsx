import { useId, useRef, useState } from 'react';

import { Icon } from '../icons';
import { type Room, inWords, tooMuch } from './files';

/** Files to send along: chosen or dropped, each with a way to take it out again. */
export function Attach({
    files,
    onChange,
    room,
    error,
}: {
    files: File[];
    onChange: (files: File[]) => void;
    room: Room;
    error?: string;
}) {
    const input = useRef<HTMLInputElement>(null);
    const [over, setOver] = useState(false);
    const help = useId();
    const add = (more: FileList | null) => {
        if (more) onChange([...files, ...more]);
        // The same file can be chosen again after it was taken out.
        if (input.current) input.current.value = '';
    };
    const wrong = tooMuch(files, room) ?? error;
    return (
        <div>
            <div
                onDragOver={(event) => {
                    event.preventDefault();
                    setOver(true);
                }}
                onDragLeave={() => setOver(false)}
                onDrop={(event) => {
                    event.preventDefault();
                    setOver(false);
                    add(event.dataTransfer.files);
                }}
                className={`flex flex-wrap items-center gap-x-3 gap-y-2 rounded-lg border border-dashed p-2 pr-3 text-sm ${
                    over ? 'border-sign bg-tint' : 'border-rule'
                }`}
            >
                <button
                    type="button"
                    onClick={() => input.current?.click()}
                    className="flex min-h-10 items-center gap-2 rounded-lg border border-rule bg-white px-3 font-medium hover:bg-paper"
                >
                    <Icon name="upload" className="size-4" />
                    Attach files
                </button>
                <span id={help} className="min-w-0 flex-1 basis-48 text-muted">
                    Or drop them here: pictures, PDFs and text.
                </span>
                <input
                    ref={input}
                    type="file"
                    multiple
                    tabIndex={-1}
                    aria-hidden="true"
                    className="sr-only"
                    onChange={(event) => add(event.target.files)}
                />
            </div>
            {files.length > 0 && (
                <ul className="mt-2 flex flex-wrap gap-2" aria-label="Attached files">
                    {files.map((file, index) => (
                        <li
                            key={`${file.name}-${index}`}
                            className="flex max-w-full items-center gap-2 rounded-lg bg-paper py-1 pr-1 pl-3 text-sm"
                        >
                            <span className="min-w-0 truncate" dir="auto">
                                {file.name}
                            </span>
                            <span className="shrink-0 text-muted">{inWords(file.size)}</span>
                            <button
                                type="button"
                                aria-label={`Take out ${file.name}`}
                                onClick={() => onChange(files.filter((_, other) => other !== index))}
                                className="flex size-8 shrink-0 items-center justify-center rounded-md text-muted hover:bg-white hover:text-stop"
                            >
                                <Icon name="stop" className="size-4" />
                            </button>
                        </li>
                    ))}
                </ul>
            )}
            {wrong && (
                <p role="alert" className="mt-2 text-sm text-stop">
                    {wrong}
                </p>
            )}
        </div>
    );
}
