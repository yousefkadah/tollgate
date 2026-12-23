import { type ReactNode, useState } from 'react';

import CommandBox from '../CommandBox';
import { Icon } from '../icons';

/** An image with the project's packages: its name, and the command that builds it. */
export interface Build {
    image: string;
    command: string;
}

export const input = 'w-full rounded-lg border border-rule px-3 py-2 focus:border-sign';

export function Field({
    name,
    label,
    hint,
    error,
    children,
}: {
    name: string;
    label: string;
    hint?: ReactNode;
    error?: string;
    children: ReactNode;
}) {
    return (
        <div>
            <label htmlFor={name} className="mb-1 block text-sm font-medium">
                {label}
            </label>
            {children}
            {error && <p className="mt-1 text-sm text-stop">{error}</p>}
            {hint && <p className="mt-1 text-xs text-muted">{hint}</p>}
        </div>
    );
}

/** The image, with how to build one that has the project's packages: the sandbox can't download any. */
export function ImageField({ given, build, error }: { given: string; build: Build | null; error?: string }) {
    const [image, setImage] = useState(given);
    const [name, digest] = given.split('@');
    return (
        <>
            <Field
                name="image"
                label="The Docker image it runs in"
                error={error}
                hint={
                    digest && image === given ? (
                        <>
                            Pinned, so every run uses this exact version.{' '}
                            <button
                                type="button"
                                onClick={() => setImage(name)}
                                className="font-medium text-sign underline underline-offset-2"
                            >
                                Use the version {name} has now
                            </button>
                        </>
                    ) : (
                        'Tollgate pins it to the version it has now, so every run uses the same one.'
                    )
                }
            >
                <input
                    id="image"
                    name="image"
                    required
                    placeholder="node:24-bookworm-slim"
                    value={image}
                    onChange={(event) => setImage(event.target.value)}
                    className={`${input} font-mono text-sm`}
                />
            </Field>
            <div className="rounded-lg bg-amber/10 p-4 text-sm ring-1 ring-amber/50">
                <p className="flex items-start gap-2">
                    <Icon name="warning" className="mt-0.5 size-4 shrink-0" />
                    <span>
                        <span className="font-medium">Does the command need installed packages?</span> The sandbox
                        can&apos;t download them, so they must be in the image.{' '}
                        {build ? 'Build one that has them:' : 'Build one that has them, and name it here.'}
                    </span>
                </p>
                {build && (
                    <div className="mt-3 space-y-3">
                        <CommandBox command={build.command} />
                        {image === build.image ? (
                            <p className="flex items-center gap-1.5 font-medium text-sign">
                                <Icon name="check" className="size-4" />
                                Checks will run in {build.image}. Build it before you go on.
                            </p>
                        ) : (
                            <button
                                type="button"
                                onClick={() => setImage(build.image)}
                                className="rounded-lg border border-rule bg-white px-3 py-1.5 font-medium text-sign hover:border-sign"
                            >
                                Use this image
                            </button>
                        )}
                    </div>
                )}
            </div>
        </>
    );
}
