import { useLayoutEffect, useRef, useState } from 'react';

/** How wide the element with the returned `ref` is drawn, `first` until it is. */
export function useWidth(first = 800) {
    const ref = useRef<HTMLDivElement>(null);
    const [width, setWidth] = useState(first);
    useLayoutEffect(() => {
        const node = ref.current;
        if (!node) return;
        const measure = () => setWidth(Math.max(240, Math.round(node.clientWidth)));
        measure();
        const watch = new ResizeObserver(measure);
        watch.observe(node);
        return () => watch.disconnect();
    }, []);
    return [ref, width] as const;
}
