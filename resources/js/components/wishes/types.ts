import type { AgentRun, Provider, RunStep } from '../../types';
import type { Working } from '../ownComputer/words';

/** What an agent asks, with its own choice first. */
export interface Question {
    question: string;
    answers: string[];
    why: string | null;
}

export interface PlannedTask {
    /** The folder of its project. */
    project: string;
    title: string;
    what: string;
    done_when: string[];
    keep: string[];
    builds_on: { what: string; path: string; line: number | null }[];
    /** The tasks that are merged before it, by number from 1. */
    waits_for: number[];
}

export interface Piece {
    project: string;
    title: string;
    what: string;
}

/** What an agent made of a wish. */
export interface Plan {
    /** What tells it from every other, so a yes is to the one its person read. */
    digest: string;
    wish: string;
    first: string;
    /** What the wish speaks of and the agent wasn't given. */
    missing: string[];
    questions: Question[];
    tasks: PlannedTask[];
    unchanged: { project: string; why: string }[];
    /** What a person has to do. */
    by_hand: string[];
    later: Piece[];
}

/** What a person makes of a plan. Numbers count from 1. */
export interface Corrections {
    /** One for each question, empty where the agent's own holds. */
    answers: string[];
    without: number[];
    added: number[];
    note: string | null;
}

export type Far = 'waits' | 'problem' | 'open' | 'stopped' | 'merged' | 'left_out';

/** A task that was started, and how far it is. */
export interface Going {
    id: number;
    number: number;
    /** The ID of its project. */
    project: number;
    title: string;
    /** Everything its agent is told. */
    task: string;
    waits_for: number[];
    far: Far;
    /** Why it didn't start. */
    problem: string | null;
    run:
        | (Pick<AgentRun, 'id' | 'status' | 'failure' | 'attempt'> & {
              /** Whether its agent is on a person's own computer and isn't at work. */
              left_alone: boolean;
              steps: RunStep[];
          })
        | null;
}

export type State = 'reading' | 'plan' | 'problem' | 'going' | 'done';

export interface NamedTicket {
    provider: Provider;
    reference: string;
    url: string;
}

export interface Wish {
    id: number;
    title: string;
    words: string;
    ticket: NamedTicket | null;
    files: {
        name: string;
        bytes: number;
        /** The ticket it holds the text of. */
        ticket: NamedTicket | null;
    }[];
    /** Who asked. */
    by: string;
    asked_at: string;
    place: Place;
    state: State;
    /** What Claude Code does while it reads. */
    agents: Working[];
    stopping: boolean;
    /** The run that reads, in the sandbox. */
    run: number | null;
    /** Whether there is a plan already, and this is for a better one. */
    again: boolean;
    problem: string | null;
    said: string | null;
    chosen: Corrections | null;
    started_at: string | null;
    finished_at: string | null;
}

/** Where the agent that plans works. */
export type Place = 'own_computer' | 'sandbox';

/** A project a wish may touch. */
export interface Touched {
    id: number;
    name: string;
    /** What the plan calls it. */
    folder: string;
    code_host: 'local' | 'github' | 'gitlab' | 'azure_devops' | 'bitbucket';
    /** Whether it has a command of its own that writes changes. */
    command: boolean;
}
