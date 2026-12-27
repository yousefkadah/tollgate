import { describe, expect, it } from 'vite-plus/test';

import { everyone } from '../components/task/cast';
import { endOf, statesAt } from '../components/task/moments';
import { cast, says, stories, tale, words } from './task';

describe('the task on the website', () => {
    it('says something of every moment, and of no other', () => {
        expect(Object.keys(words)).toEqual(tale.moments.map((moment) => moment.key));
        for (const story of stories) {
            story.moments.forEach((_, index) => expect(says(story, index).text).not.toBe(''));
        }
    });

    it('waits for a person twice: for the plan’s start, and for the approval', () => {
        const waits = tale.moments.filter((moment) => endOf(moment).some((load) => load.tone === 'you'));
        expect(waits.map((moment) => moment.key)).toEqual(['plan', 'gate']);
    });

    it('is over at its end', () => {
        const last = tale.moments.length - 1;
        expect(tale.here).toBe(last);
        expect(new Set(Object.values(statesAt(cast, tale, last)))).toEqual(new Set(['done']));
    });

    it('gives every writer files that nobody else may change', () => {
        const paths = everyone(cast).flatMap((member) => member.part?.paths ?? []);
        expect(paths.length).toBeGreaterThan(2);
        expect(new Set(paths).size).toBe(paths.length);
    });

    it('can go wrong in a few ways, each at another place on the road', () => {
        expect(stories.map((story) => story.key)).toEqual(['test', 'wrong', 'back', 'late']);
    });
});
