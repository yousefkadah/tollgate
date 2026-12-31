/** How long the next page may take before the button that opens it works again. */
const LONGEST_MS = 20_000;

/**
 * Goes to another page, and waits until this one is left. Until then its button has to stay busy:
 * a second press would start a second sign-in, and a service may accept only one of the two.
 */
export function leaving(go: () => void): Promise<void> {
    return new Promise((left) => {
        const late = setTimeout(left, LONGEST_MS);
        const gone = () => {
            clearTimeout(late);
            left();
        };
        window.addEventListener('pagehide', gone, { once: true });
        go();
    });
}
