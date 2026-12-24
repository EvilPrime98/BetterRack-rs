export const stripPage = ($strip: HTMLElement) =>
    Math.round(Math.abs($strip.scrollLeft) / $strip.clientWidth) + 1;

/**
 * In the paged modes, the element that scrolls within the current page or spread: the shown
 * figure of the horizontal strip, or the viewer holding the book.
 */
export function pagedScroller($section: HTMLElement): HTMLElement | null {
    const $viewer = $section.querySelector<HTMLElement>('[data-viewer]');
    if (!$viewer || $section.dataset.mode === 'book') return $viewer;
    return ($viewer.children[stripPage($section) - 1] as HTMLElement | undefined) ?? null;
}
