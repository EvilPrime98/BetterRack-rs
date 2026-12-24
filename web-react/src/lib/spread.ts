/** First and last page (1-based) visible at once; equal when a page is on its own. */
export type TSpread = [number, number];

/**
 * The spread `page` belongs to. The cover and `wide` pages stand alone, and pairing starts over
 * after a wide page because it fills both sides.
 */
export function spreadAt(page: number, total: number, wide: (page: number) => boolean): TSpread {
    if (page <= 1 || wide(page)) return [page, page];
    let runStart = page;
    while (runStart > 2 && !wide(runStart - 1)) --runStart;
    const first = page - ((page - runStart) % 2);
    return first < total && !wide(first + 1) ? [first, first + 1] : [first, first];
}

/**
 * The leaves of a spread, sized per unit of book height; `ratio` is width / height. A page on its
 * own is sized as if it had a facing page, so the book keeps its size when it opens and closes.
 */
export function bookLayout([first, last]: TSpread, ratio: (page: number) => number) {
    const a = ratio(first);
    const wide = first === last && a > 1;
    const leftW = wide ? a / 2 : a;
    const rightW = wide ? a / 2 : ratio(last);
    const alone = first === last && !wide;
    return {
        /** Both sides together, open or not. */
        span: leftW + rightW,
        left: !alone || first > 1 ? { page: first, w: leftW, half: wide } : null,
        right: !alone || first === 1 ? { page: last, w: rightW, half: wide } : null,
    };
}
