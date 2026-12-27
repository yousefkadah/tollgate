import { router } from '@inertiajs/react';
import { useEffect } from 'react';

/** Asks for a part of the page again when the person comes back to it, from their terminal for example. */
export function useWhenBack(on: boolean, part: { only: string[] }) {
    useEffect(() => {
        if (!on) return;
        const look = () => document.visibilityState === 'visible' && router.reload(part);
        window.addEventListener('focus', look);
        document.addEventListener('visibilitychange', look);
        return () => {
            window.removeEventListener('focus', look);
            document.removeEventListener('visibilitychange', look);
        };
    }, [on, part]);
}
