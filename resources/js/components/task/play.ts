import { type RefObject, useEffect, useRef, useState } from 'react';

import type { Told } from '../map/story';
import type { Doing, Showing } from './TaskStage';
import { type Cast, everyone, isOver } from './cast';
import { type Tale, endOf, momentOf, statesAt, trackFor } from './moments';
import { type WhatIf, trackIn } from './whatif';

/** How long a moment stays while it plays, from its start: as long as its words take to read. */
const readingTime = (text: string) => Math.min(6500, Math.max(2600, 1200 + text.length * 34));
/** How long it stays at least once its trucks stand. */
const REST_MS = 900;

/** What the road shows. */
interface View {
    /** The story of what could happen that it tells, or `null` for the task itself. */
    story: WhatIf['key'] | null;
    /** The moment somebody looks at, or `null` for where the task is. */
    at: string | null;
    playing: boolean;
    paused: boolean;
    /** Whether somebody went there, so nothing on the way is shown. */
    jumped: boolean;
    /** Counts what was played, so the same can be played again. */
    round: number;
}

/**
 * A task's road as a person looks at it: moment by moment or played, the task itself or a story of
 * what could happen to it, with the agent whose card is open.
 */
export function usePlay<Words extends { text: string }>({
    told,
    cast,
    tale,
    stories,
    tell,
    from = null,
}: {
    told: Told;
    cast: Cast;
    tale: Tale;
    stories: WhatIf[];
    /** What is said of a moment of a story, or of the task itself. */
    tell: (story: WhatIf | null, index: number) => Words;
    /** The moment to begin at, unless it is where the task is. */
    from?: string | null;
}) {
    const [view, setView] = useState<View>({
        story: null,
        at: from,
        playing: false,
        paused: false,
        jumped: false,
        round: 0,
    });
    const [who, setWho] = useState<string | null>(null);
    const [rested, setRested] = useState<string | null>(null);

    const story = stories.find((one) => one.key === view.story) ?? null;
    const moments = story?.moments ?? tale.moments;
    const looked = moments.findIndex((moment) => moment.key === view.at);
    const index = looked !== -1 ? looked : story ? 0 : tale.here;
    const moment = moments[index];
    const last = story ? moments.length - 1 : tale.here;
    // A step the task hasn't reached is told, but nothing on the road is there yet.
    const shown = Math.min(index, last);
    const words = tell(story, index);

    const showing: Showing = {
        story: `${story?.key ?? 'run'}:${view.round}`,
        moments,
        index: shown,
        first: story ? story.start : view.round > 0 ? [{ ...endOf(moments[0])[0], at: 'inside' }] : undefined,
        on: !view.jumped,
    };
    const now = `${showing.story}/${moments[shown].key}`;
    const waits = endOf(moments[shown]).find((load) => load.tone === 'you' && ['plan', 'gate'].includes(load.at));
    const acting = story?.cast ?? cast;
    const doing: Doing = {
        states: statesAt(acting, { moments, here: story ? -1 : tale.here }, shown),
        waits: waits ? (waits.at as 'plan' | 'gate') : null,
        checking: moments[shown].about === 'checks',
    };

    const began = useRef(0);
    useEffect(() => {
        began.current = performance.now();
    }, [now]);
    useEffect(() => {
        if (!view.playing || view.paused || rested !== now) return;
        const next = () =>
            setView((was) =>
                index < last
                    ? { ...was, at: moments[index + 1].key, jumped: false }
                    : { ...was, at: story ? moment.key : null, playing: false },
            );
        const timer = setTimeout(
            next,
            Math.max(REST_MS, readingTime(words.text) - (performance.now() - began.current)),
        );
        return () => clearTimeout(timer);
    }, [view.playing, view.paused, rested, now, index, last]);

    /** Goes to a moment of what is shown, or to where the task is. */
    const go = (to: number | null) =>
        setView((was) => ({
            ...was,
            story: to === null ? null : was.story,
            at: to === null || (!story && to === tale.here) ? null : moments[to].key,
            playing: false,
            jumped: true,
        }));
    /** Plays a story, or the task itself, from its start. */
    const play = (key: View['story']) => {
        setWho(null);
        setView((was) => ({
            story: key,
            at: (stories.find((one) => one.key === key)?.moments ?? tale.moments)[0].key,
            playing: true,
            paused: false,
            jumped: false,
            round: was.round + 1,
        }));
    };
    /** Goes to the task's own moment for a step, or for a place on the road. */
    const goTo = (what: Parameters<typeof momentOf>[1]) => {
        const at = momentOf(tale, what);
        if (at === null) return;
        setWho(null);
        setView((was) => ({
            ...was,
            story: null,
            at: at === tale.here ? null : tale.moments[at].key,
            playing: false,
            jumped: true,
        }));
    };
    /** Holds what plays, or plays on from the moment somebody looks at. */
    const hold = (paused: boolean) => setView((was) => ({ ...was, playing: true, paused }));

    const members = everyone(acting);
    /** Opens or closes somebody's card. What plays waits meanwhile. */
    const open = (key: string) => {
        setWho(who === key ? null : key);
        setView((was) => ({ ...was, paused: was.playing }));
    };
    /** Opens or closes an agent's card, or goes to the moment that is about a place. */
    const press = (key: string) => {
        if (members.some((member) => member.key === key)) open(key);
        else if (key === 'back' && moment.about !== 'back') {
            // Nothing was turned back, so it shows what would be.
            const refused = stories.find((one) => one.moments.some(({ about }) => about === 'back'));
            if (refused) play(refused.key);
        } else if (!story) {
            goTo({ about: key });
        }
    };

    return {
        story,
        moments,
        moment,
        index,
        last,
        words,
        playing: view.playing,
        paused: view.paused,
        /** Who works on what is shown, on which road, and how they stand. */
        cast: acting,
        track: story ? trackIn(told, story) : trackFor(told, cast),
        doing,
        showing,
        /** Whether nothing more comes of what is shown: whoever wasn't there yet won't be. */
        over: !story && isOver(told),
        /** The agent whose card is open. */
        member: members.find((one) => one.key === who) ?? null,
        /** Whose card is open, an agent's or anybody else's. */
        who,
        open,
        press,
        close: () => setWho(null),
        go,
        goTo,
        play,
        hold,
        /** Once every truck stands. */
        rests: () => {
            setRested(now);
            if (view.jumped) setView((was) => ({ ...was, jumped: false }));
        },
    };
}

/** Brings the card of whoever was pressed into view, with as much of the road above it as there is room for. */
export function useInSight(card: RefObject<HTMLElement | null>, open: string | null) {
    useEffect(() => {
        const box = open === null ? undefined : card.current?.getBoundingClientRect();
        if (!box) return;
        const high = window.innerHeight;
        // Half a window of it says enough at first, so the road stays on a phone's screen.
        const below = Math.max(0, box.top + Math.min(box.height, high / 2) - high);
        const calm = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
        window.scrollBy({ top: box.top < 0 ? box.top - 16 : below, behavior: calm ? 'auto' : 'smooth' });
    }, [open]);
}
