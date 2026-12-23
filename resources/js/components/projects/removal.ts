/**
 * The command that takes links to other repositories off a branch, without touching what is
 * in their folders. `null` if a path isn't plain: a repository chooses its paths, and nothing
 * it chose may turn into another command.
 */
export function removal(paths: string[]): string | null {
    const plain = paths.every((path) => /^[\w.][\w.@+/-]*$/.test(path));
    return plain && paths.length > 0 ? `git rm --cached -- ${paths.join(' ')}` : null;
}
