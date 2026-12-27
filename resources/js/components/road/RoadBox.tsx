import {
    type PointerEvent,
    type ReactNode,
    type RefObject,
    useCallback,
    useEffect,
    useLayoutEffect,
    useRef,
    useState,
} from 'react';

import { Icon, type IconName } from '../icons';
import { Logo, agentLogos } from '../logos';
import { type Label, type Taken, hung } from './labels';
import { type Paper, type Scene, paperOn } from './scene';

/** A road on a page: where it is drawn, and what hangs over it. */
export interface Road<S extends Scene> {
    box: RefObject<HTMLDivElement | null>;
    logos: RefObject<HTMLDivElement | null>;
    stage: RefObject<S | null>;
    /** Whether this browser can't draw it. */
    failed: boolean;
    /**
     * Hangs an element over a truck, for `truck:` and its number, or over the point in its `data-at`.
     * One with `data-driving` is there only while its truck drives, and `data-hangs` says how it hangs.
     * It gets the length of the line to what it names as `--stem`. One for `busy:` stays where it is.
     */
    hang: (key: string) => (tag: HTMLElement | null) => void;
}

/** Makes a road once its box is there, and keeps it as large as the box. */
export function useRoad<S extends Scene>(make: (paper: Paper) => S): Road<S> {
    const box = useRef<HTMLDivElement>(null);
    const logos = useRef<HTMLDivElement>(null);
    const stage = useRef<S | null>(null);
    const tags = useRef(new Map<string, HTMLElement>());
    const first = useRef(make);
    const [failed, setFailed] = useState(false);

    useEffect(() => {
        const around = box.current;
        if (!around) return;
        const canvas = document.createElement('canvas');
        canvas.className = 'absolute inset-0 size-full';
        canvas.setAttribute('aria-hidden', 'true');
        around.prepend(canvas);
        const logo = (service: string) => {
            const drawing = logos.current?.querySelector(`[data-logo="${CSS.escape(service)}"] svg`);
            if (!drawing) return null;
            const own = drawing.cloneNode(true) as SVGElement;
            own.setAttribute('width', '256');
            own.setAttribute('height', '256');
            return new XMLSerializer().serializeToString(own);
        };
        const calm = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
        const drawn = () => stage.current && hangAll(stage.current, tags.current);
        const paper = paperOn(canvas, { logo, calm, drawn });
        if (!paper) {
            canvas.remove();
            setFailed(true);
            return;
        }
        const made = first.current(paper);
        stage.current = made;
        // What it looks at first depends on the size, which the observer tells only later.
        made.resize(around.clientWidth, around.clientHeight);
        const sizes = new ResizeObserver(([entry]) => made.resize(entry.contentRect.width, entry.contentRect.height));
        sizes.observe(around);
        // Nothing is drawn for a road nobody sees.
        const sight = new IntersectionObserver(([entry]) => made.show(entry.isIntersecting));
        sight.observe(around);
        const zoom = (event: WheelEvent) => {
            if (!event.ctrlKey && !event.metaKey) return;
            event.preventDefault();
            made.look((camera) => camera.zoomBy(Math.exp(-event.deltaY * 0.004)));
        };
        around.addEventListener('wheel', zoom, { passive: false });
        const end = () => {
            if (stage.current !== made) return;
            stage.current = null;
            canvas.removeEventListener('webglcontextlost', lost);
            around.removeEventListener('wheel', zoom);
            sizes.disconnect();
            sight.disconnect();
            made.close();
            canvas.remove();
        };
        // Without its road the page goes on, and waits for no truck that can't arrive any more.
        const lost = () => {
            end();
            setFailed(true);
        };
        canvas.addEventListener('webglcontextlost', lost);
        return end;
    }, []);

    // A name that is new hangs in its place before anyone sees it, whenever the next picture comes.
    useLayoutEffect(() => {
        if (stage.current) hangAll(stage.current, tags.current);
    });

    const register = useCallback(
        (key: string) => (tag: HTMLElement | null) => {
            if (tag) tags.current.set(key, tag);
            else tags.current.delete(key);
        },
        [],
    );
    return { box, logos, stage, failed, hang: register };
}

/** While `big`, the page behind stands still. Escape goes back to it, and so does a link to a place on it. */
export function useWindow(big: boolean, onBack: () => void) {
    const back = useRef(onBack);
    back.current = onBack;
    useEffect(() => {
        if (!big) return;
        const out = (event: KeyboardEvent) => event.key === 'Escape' && back.current();
        const press = ({ target }: MouseEvent) => {
            if (target instanceof Element && target.closest('a[href^="#"]')) back.current();
        };
        const { overflow } = document.body.style;
        document.body.style.overflow = 'hidden';
        window.addEventListener('keydown', out);
        window.addEventListener('click', press);
        return () => {
            document.body.style.overflow = overflow;
            window.removeEventListener('keydown', out);
            window.removeEventListener('click', press);
        };
    }, [big]);
}

/** The frame around a road: a person moves the view here, and presses what is on it. */
export function RoadBox<S extends Scene>({
    road,
    label,
    size,
    agents,
    hosts,
    pointing,
    onPress,
    onPoint,
    big,
    onBig,
    children,
}: {
    road: Road<S>;
    label: string;
    /** Its height while it isn't as large as the window. */
    size: string;
    /** Whose logos the road shows. */
    agents: string[];
    hosts: string[];
    /** Whether the pointer is on something one can press. */
    pointing: boolean;
    onPress: (x: number, y: number) => void;
    /** Where the pointer is, or `null` once it left. */
    onPoint: (at: [number, number] | null) => void;
    big: boolean;
    onBig: (big: boolean) => void;
    children: ReactNode;
}) {
    const { box, logos, stage, hang } = road;
    const [dark, setDark] = useState(false);
    const held = useRef<{ x: number; y: number; moved: boolean } | null>(null);

    useEffect(() => {
        if (!stage.current) return;
        stage.current.dark = dark;
        stage.current.wake();
    }, [dark, stage]);

    const place = (event: PointerEvent): [number, number] => {
        const around = box.current!.getBoundingClientRect();
        return [event.clientX - around.left, event.clientY - around.top];
    };
    const onButton = (event: PointerEvent) => (event.target as HTMLElement).closest('button') !== null;
    const press = (event: PointerEvent<HTMLDivElement>) => {
        if (event.button !== 0 || onButton(event)) return;
        held.current = { x: event.clientX, y: event.clientY, moved: false };
        event.currentTarget.setPointerCapture(event.pointerId);
    };
    const move = (event: PointerEvent<HTMLDivElement>) => {
        if (!stage.current) return;
        const from = held.current;
        if (from) {
            const [dx, dy] = [event.clientX - from.x, event.clientY - from.y];
            if (!from.moved && Math.hypot(dx, dy) < 6) return;
            // On a phone the page scrolls up and down, so the road moves only from side to side.
            stage.current.look((camera) => camera.drag(dx, event.pointerType === 'mouse' ? dy : 0));
            held.current = { x: event.clientX, y: event.clientY, moved: true };
        } else if (event.pointerType === 'mouse' && !onButton(event)) {
            onPoint(place(event));
        }
    };
    const drop = (event: PointerEvent<HTMLDivElement>) => {
        const from = held.current;
        held.current = null;
        if (from && !from.moved && event.type === 'pointerup') onPress(...place(event));
    };
    const act = (how: Parameters<Scene['look']>[0]) => () => stage.current?.look(how);

    return (
        <div
            ref={box}
            role="group"
            aria-label={label}
            onPointerDown={press}
            onPointerMove={move}
            onPointerUp={drop}
            onPointerCancel={drop}
            onPointerLeave={() => onPoint(null)}
            className={`relative isolate min-h-0 w-full touch-pan-y overflow-hidden select-none ${pointing ? 'cursor-pointer' : 'cursor-grab active:cursor-grabbing'} ${
                big ? 'h-full' : size
            } ${dark ? 'bg-[#313c5f]' : 'bg-paper'}`}
        >
            <div ref={logos} hidden>
                {agents.map((agent) => (
                    <span key={agent} data-logo={agent}>
                        {agentLogos[agent] ? (
                            <Logo service={agentLogos[agent]} name="" bare />
                        ) : (
                            <Icon name="terminal" />
                        )}
                    </span>
                ))}
                {hosts.map((host) => (
                    <span key={host} data-logo={host}>
                        {host === 'local' ? <Icon name="folder" /> : <Logo service={host} name="" bare />}
                    </span>
                ))}
            </div>
            {children}
            <div
                ref={hang('busy:view')}
                role="group"
                aria-label="The view"
                className="absolute top-3 right-3 z-10 flex rounded-lg border border-rule bg-white/95 p-0.5 shadow-sm"
            >
                <Control label="Closer" icon="plus" onClick={act((camera) => camera.zoomBy(1.35))} />
                <Control label="Further away" icon="minus" onClick={act((camera) => camera.zoomBy(1 / 1.35))} />
                <Control label="Turn left" icon="turnLeft" onClick={act((camera) => camera.turnBy(-0.3))} wide />
                <Control label="Turn right" icon="turnRight" onClick={act((camera) => camera.turnBy(0.3))} wide />
                <Control label="The whole road" icon="whole" onClick={act((camera) => camera.whole())} />
                <Control
                    label={dark ? 'Make it day' : 'Make it night'}
                    icon="moon"
                    on={dark}
                    onClick={() => setDark(!dark)}
                    wide
                />
                <Control
                    label={big ? 'Back to the page' : 'Fill the window'}
                    icon={big ? 'minimize' : 'maximize'}
                    onClick={() => onBig(!big)}
                />
            </div>
        </div>
    );
}

function Control({
    label,
    icon,
    onClick,
    on,
    wide = false,
}: {
    label: string;
    icon: IconName;
    onClick: () => void;
    on?: boolean;
    /** Whether it is left out where there is little room. */
    wide?: boolean;
}) {
    return (
        <button
            type="button"
            onClick={onClick}
            aria-label={label}
            aria-pressed={on}
            title={label}
            className={`size-9 items-center justify-center rounded-md hover:bg-paper hover:text-sign ${on ? 'bg-tint text-sign' : 'text-muted'} ${wide ? 'hidden sm:flex' : 'flex'}`}
        >
            <Icon name={icon} />
        </button>
    );
}

/** How high above the ground a truck's name hangs. */
const NAME = 3.3;

/** Hangs every name over what it names. What is `busy` stands still, and no name goes there. */
function hangAll({ camera, fleet }: Scene, tags: Map<string, HTMLElement>) {
    const busy: Taken[] = [];
    const names: { tag: HTMLElement; label: Label }[] = [];
    for (const [key, tag] of tags) {
        const [kind, id] = key.split(':');
        if (kind === 'busy') {
            const [half, high] = [tag.offsetWidth / 2, tag.offsetHeight];
            busy.push({ x: tag.offsetLeft + half, y: tag.offsetTop + high, half, high });
            continue;
        }
        const truck = kind === 'truck' ? fleet.trucks.get(Number(id)) : undefined;
        const at = truck ? [truck.x, NAME, truck.z] : tag.dataset.at?.split(',').map(Number);
        const parked = truck && 'driving' in tag.dataset && truck.legs.length === 0;
        // One still in its garage has no name yet.
        if (!at || parked || (truck && truck.z < -8.8)) {
            tag.style.visibility = 'hidden';
            continue;
        }
        const [x, y] = camera.onScreen(at[0], at[1], at[2]);
        const [half, high] = [tag.offsetWidth / 2 + 2, tag.offsetHeight + 3];
        const hangs = (tag.dataset.hangs ?? 'over') as Label['hangs'];
        names.push({ tag, label: { x, y, half, high, first: 'first' in tag.dataset, hangs } });
    }
    const places = hung(
        names.map(({ label }) => label),
        camera.size,
        busy,
    );
    names.forEach(({ tag, label }, index) => {
        const place = places[index];
        tag.style.visibility = place ? '' : 'hidden';
        if (!place) return;
        const { x, y, stem } = place;
        tag.style.transform = `translate(${x.toFixed(1)}px, ${y.toFixed(1)}px) translate(-50%, -100%)`;
        // The line to what it names, from its edge down or up.
        tag.style.setProperty('--stem', `${stem.toFixed(1)}px`);
        tag.style.setProperty('--stem-at', `${(label.x - x + tag.offsetWidth / 2).toFixed(1)}px`);
    });
}
