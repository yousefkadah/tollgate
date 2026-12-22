/** How long a spinner shows at least, so a quick answer doesn't look like a flicker. */
const LEAST_MS = 400;

let pressed: HTMLElement | null = null;

const nothing = () => {};

/** What shows the work a press starts: any button, and a link with an icon the spinner can replace. */
const pressable = (target: EventTarget | null) =>
    target instanceof Element ? target.closest<HTMLElement>('button, a:has(> svg)') : null;

/**
 * Shows a spinner on the button whose press is being handled, until the returned function is called.
 * Work that no press started, such as a page that refreshes itself, shows none.
 */
export function begin(): () => void {
    const button = pressed;
    if (!button || button.dataset.busy) return nothing;
    const started = Date.now();
    const icon = button.querySelector(':scope > svg');
    if (icon) button.style.setProperty('--busy-size', `${icon.getBoundingClientRect().width}px`);
    button.dataset.busy = getComputedStyle(button).display.includes('flex') ? 'row' : 'text';
    button.setAttribute('aria-busy', 'true');
    return () => {
        const stop = () => {
            delete button.dataset.busy;
            button.removeAttribute('aria-busy');
            button.style.removeProperty('--busy-size');
        };
        setTimeout(stop, Math.max(0, LEAST_MS - (Date.now() - started)));
    };
}

/** Notices presses before the page handles them, and drops one on a button that still works. */
export function watchPresses() {
    const press = (button: HTMLElement | null) => {
        pressed = button;
        // Past this, whatever starts was not started by the press.
        setTimeout(() => {
            if (pressed === button) pressed = null;
        });
    };
    document.addEventListener(
        'click',
        (event) => {
            const button = pressable(event.target);
            if (button?.dataset.busy) {
                event.preventDefault();
                event.stopImmediatePropagation();
                return;
            }
            press(button);
        },
        true,
    );
    document.addEventListener(
        'submit',
        (event) => {
            if (event.submitter) press(event.submitter);
        },
        true,
    );
}
