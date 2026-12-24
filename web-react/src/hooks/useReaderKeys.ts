import { useEffect } from 'react';
import type { RefObject } from 'react';
import type { IShortcut } from '@/lib/shortcuts';
import { applyMove, readerMoveFor } from '@/lib/reader-keys';
import { pagedScroller } from '@/lib/paged';
import { SHORTCUTS } from '@/services/shortcuts.service';

export function useReaderKeys({
    pageRef,
    isBook,
    turnPage,
    goToEdge,
}: {
    pageRef: RefObject<HTMLElement | null>;
    isBook: boolean;
    turnPage: (forward: boolean) => void;
    goToEdge: (edge: 'start' | 'end') => void;
}) {
    useEffect(() => {
        const moveBy = (e: KeyboardEvent) => {
            const move = readerMoveFor(e.key, e.shiftKey);
            const $section = pageRef.current;
            if (!move || !$section) return;
            const paged = $section.dataset.mode !== 'vertical';
            if (paged && move.type === 'to') return goToEdge(move.edge);
            const $scroller = paged ? pagedScroller($section) : $section;
            if (!$scroller) return;
            const offset = $scroller.scrollTop;
            const max = $scroller.scrollHeight - $scroller.clientHeight;
            const next = applyMove(move, { offset, viewport: $scroller.clientHeight * 0.9, max });
            if (!paged || Math.abs(next - offset) > 0.5) {
                $scroller.scrollTop = next;
                return;
            }
            // A held key stops at the edge of a page that scrolls.
            if (move.type === 'by' && (!e.repeat || max <= 0.5)) turnPage(move.amount > 0);
        };

        const shortcuts: IShortcut[] = [
            { key: 'PageDown', handler: moveBy },
            { key: 'PageUp', handler: moveBy },
            { key: ' ', handler: moveBy },
            { key: ' ', shift: true, handler: moveBy },
            { key: 'ArrowDown', handler: moveBy },
            { key: 'ArrowUp', handler: moveBy },
            { key: 'Home', handler: moveBy },
            { key: 'End', handler: moveBy },
        ];
        if (isBook) {
            shortcuts.push(
                { key: 'ArrowRight', handler: () => turnPage(true) },
                { key: 'ArrowLeft', handler: () => turnPage(false) },
            );
        }
        return SHORTCUTS.register(shortcuts);
    }, [pageRef, isBook, turnPage, goToEdge]);
}
