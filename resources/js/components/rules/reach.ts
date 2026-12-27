export interface Classed {
    id: number;
    name: string;
    data_class: string;
    stopped: boolean;
}

/** How far down a version's limit on the code's sensitivity reaches. */
export interface Reach {
    /** The most sensitive code runs may handle under it. */
    limit: string;
    projects: Classed[];
}

/** From what anyone may see to what only approved models may. */
export const classes = ['public', 'internal', 'confidential', 'restricted'] as const;

/** Each kind of code with its projects, and whether the limit lets runs through to it. */
export const lanes = ({ limit, projects }: Reach) =>
    classes.map((name, index) => ({
        name,
        open: index <= classes.indexOf(limit as (typeof classes)[number]),
        projects: projects.filter((project) => project.data_class === name),
    }));

/** `shop`, `shop and site`, or `5 projects`. */
export function counted(projects: { name: string }[]): string {
    const names = projects.map((project) => project.name);
    return names.length <= 2 ? names.join(' and ') : `${names.length} projects`;
}
