import { send } from '../api';
import { leaving } from '../leaving';

/** Takes the person to GitHub to make an app, with everything it needs filled in there. */
export async function makeApp(path: string, given: Record<string, string | undefined>) {
    const answer = await send('POST', path, 'Tollgate could not start this. Try again.', given);
    // GitHub takes the app's description only as a form a browser posts.
    const form = document.createElement('form');
    form.method = 'post';
    form.action = String(answer.url);
    const manifest = document.createElement('input');
    manifest.type = 'hidden';
    manifest.name = 'manifest';
    manifest.value = String(answer.manifest);
    form.append(manifest);
    document.body.append(form);
    await leaving(() => form.submit());
    form.remove();
}
