export interface ProjectUse {
    id: number;
    /** The project that uses the other. */
    project_id: number;
    used_project_id: number;
    how: string | null;
}

/**
 * Projects in columns: one that uses none first, and each other one to the right of all it uses.
 * Projects that use each other in a circle have no such order, so a circle is cut where it closes.
 */
export function columnsOf<P extends { id: number }>(projects: P[], uses: ProjectUse[]): P[][] {
    const depths = new Map<number, number>();
    const open = new Set<number>();
    const depth = (id: number): number => {
        const known = depths.get(id);
        if (known !== undefined) return known;
        open.add(id);
        const used = uses.filter((use) => use.project_id === id && !open.has(use.used_project_id));
        const found = Math.max(-1, ...used.map((use) => depth(use.used_project_id))) + 1;
        open.delete(id);
        depths.set(id, found);
        return found;
    };
    const columns: P[][] = [];
    for (const project of projects) (columns[depth(project.id)] ??= []).push(project);
    // Cutting a circle can leave a column empty.
    return columns.filter((column) => column !== undefined);
}
