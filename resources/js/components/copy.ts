/** Copies `text` during a press, also where the browser keeps the clipboard from pages. Says whether it did. */
export async function copyText(text: string): Promise<boolean> {
    try {
        await navigator.clipboard.writeText(text);
        return true;
    } catch {
        const box = document.createElement('textarea');
        box.value = text;
        box.setAttribute('readonly', '');
        box.style.position = 'fixed';
        box.style.opacity = '0';
        const before = document.activeElement;
        document.body.append(box);
        box.select();
        try {
            return document.execCommand('copy');
        } catch {
            return false;
        } finally {
            box.remove();
            if (before instanceof HTMLElement) before.focus();
        }
    }
}
