import { type RefObject, useEffect } from 'react';

/** Calls `close` when somebody presses outside of `place` while something there is open. */
export function useAway(open: boolean, place: RefObject<HTMLElement | null>, close: () => void) {
    useEffect(() => {
        if (!open) return;
        const away = (event: PointerEvent) => {
            if (!place.current?.contains(event.target as Node)) close();
        };
        document.addEventListener('pointerdown', away);
        return () => document.removeEventListener('pointerdown', away);
    });
}
