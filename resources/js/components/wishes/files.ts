/** What people call a file they send along, in the languages its words are most often in here. */
const SENT_ALONG = [
    /\b(attached|attachments?|enclosed)\b/i,
    /\b(in|see|open|from|like) (the|this|my|our) (\w+ )?(file|pdf|document|screenshots?|pictures?|images?|mock-?ups?|spreadsheet|slides)\b/i,
    /\b(im Anhang|angehängt|beigefügt|ci-joint|pièces? jointes?|adjunt[oa]s?|allegat[oi]|em anexo|bijlage)\b/iu,
    /מצור[ףפ]|מצ["״]ב|בקובץ/u,
    /مرفق|في الملف/u,
];

/** A name with the ending of a file that someone sends, and not one of code. */
const NAMED = /[\p{L}\p{N}_)-]\.(pdf|docx?|xlsx?|pptx?|csv|txt|html?|png|jpe?g|gif|webp|heic|svg|fig|sketch|zip)\b/iu;

/** Whether someone who writes `words` seems to have a file in mind that an agent should see. */
export function speaksOfAFile(words: string): boolean {
    // An address may end like a file, and is none that can be attached.
    const said = words.replace(/\bhttps?:\/\/\S+/gi, ' ');
    return NAMED.test(said) || SENT_ALONG.some((pattern) => pattern.test(said));
}

/** The most files one may attach, and the most they may hold together. */
export interface Room {
    files: number;
    bytes: number;
}

/** Why `files` can't go along, if they can't. */
export function tooMuch(files: { size: number }[], { files: most, bytes }: Room): string | null {
    if (files.length > most) return `At most ${most} files go along with a wish.`;
    const size = files.reduce((sum, file) => sum + file.size, 0);
    return size > bytes ? `Together the files may have at most ${inWords(bytes)}.` : null;
}

export function inWords(bytes: number): string {
    if (bytes < 1024) return `${bytes} bytes`;
    const kilobytes = bytes / 1024;
    return kilobytes < 1024 ? `${Math.round(kilobytes)} KB` : `${Number((kilobytes / 1024).toFixed(1))} MB`;
}
