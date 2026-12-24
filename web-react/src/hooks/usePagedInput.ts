import { useEffect, useRef } from 'react';
import type { RefObject } from 'react';
import { pagedScroller } from '@/lib/paged';
import { useUserPrefStore } from '@/stores/userPref.store';

/** Wheel events closer together than this are one gesture. A touchpad swipe turns at most one page. */
const SWIPE_GAP_MS = 200;
/** Wheel events smaller than this come from a touchpad, not from a notched wheel. */
const TOUCHPAD_DELTA = 50;
/** Pixels the mouse may move while pressed and still count as a click. */
const DRAG_THRESHOLD = 4;
const SWIPE_MIN_PX = 50;

/**
 * Paged modes. The wheel scrolls within the page; past its edge it first moves through a grace
 * strip, so scrolling to the end does not run into the next page, and a page that fits turns at
 * once. The mouse drags a page that is larger than the viewer. A finger swipes the book over, as
 * the horizontal strip does by itself.
 */
export function usePagedInput({
    pageRef,
    enabled,
    isRtl,
    turnPage,
}: {
    pageRef: RefObject<HTMLElement | null>;
    enabled: boolean;
    isRtl: boolean;
    turnPage: (forward: boolean) => boolean;
}) {
    const dragged = useRef(false);

    useEffect(() => {
        const $section = pageRef.current;
        if (!$section || !enabled) return;

        let lastWheel = 0;
        let turned = false;
        /** Pixels past the edge; positive past the end, negative before the start. */
        let past = 0;
        let $moved: HTMLElement | null = null;
        let holdTimer: ReturnType<typeof setTimeout> | undefined;
        let drag: { $el: HTMLElement; x: number; y: number; left: number; top: number } | null =
            null;

        const setPast = (value: number, $scroller: HTMLElement | null) => {
            clearTimeout(holdTimer);
            past = value;
            if ($moved && $moved !== $scroller) $moved.style.translate = '';
            $moved = $scroller;
            if (!$moved) return;
            $moved.style.transition = 'translate 0.15s ease-out';
            $moved.style.translate = `0 ${-past}px`;
            if (past !== 0) {
                holdTimer = setTimeout(
                    () => setPast(0, $moved),
                    useUserPrefStore.getState().getPref('turnGraceHoldMs'),
                );
            }
        };

        const onWheel = (e: WheelEvent) => {
            if (e.ctrlKey) return;
            const vertical = Math.abs(e.deltaY) > Math.abs(e.deltaX);
            // The strip turns sideways scrolling into page turns by itself.
            if (!vertical && $section.dataset.mode !== 'book') return;
            const d = vertical ? e.deltaY : e.deltaX;
            const $scroller = pagedScroller($section);
            if (d === 0 || !$scroller) return;

            const touchpad = e.deltaMode === 0 && Math.abs(d) < TOUCHPAD_DELTA;
            const sameGesture = e.timeStamp - lastWheel < SWIPE_GAP_MS;
            lastWheel = e.timeStamp;
            turned &&= sameGesture;
            // What is left of the swipe that turned the page must not scroll the new one.
            if (touchpad && turned) return e.preventDefault();

            // Scrolling back leaves the grace strip before it moves the page.
            if (vertical && past * d < 0) {
                e.preventDefault();
                const left = past + d;
                return setPast(left * past > 0 ? left : 0, $scroller);
            }

            const offset = vertical ? $scroller.scrollTop : $scroller.scrollLeft;
            const max = vertical
                ? $scroller.scrollHeight - $scroller.clientHeight
                : $scroller.scrollWidth - $scroller.clientWidth;
            if (d > 0 ? offset < max - 1 : offset > 0.5) return;

            e.preventDefault();
            if (vertical && max > 1) {
                const next = past + d;
                if (Math.abs(next) <= useUserPrefStore.getState().getPref('turnGracePx')) {
                    return setPast(next, $scroller);
                }
            } else if (touchpad && sameGesture) {
                return;
            }
            setPast(0, $scroller);
            const forward = d > 0 !== (!vertical && isRtl);
            turned = turnPage(forward) || turned;
        };

        const onPointerDown = (e: PointerEvent) => {
            dragged.current = false;
            const $el = pagedScroller($section);
            if (e.pointerType !== 'mouse' || e.button !== 0 || !$el) return;
            drag = { $el, x: e.clientX, y: e.clientY, left: $el.scrollLeft, top: $el.scrollTop };
        };

        const onPointerMove = (e: PointerEvent) => {
            if (!drag) return;
            if (!(e.buttons & 1)) {
                drag = null;
                return;
            }
            const dx = e.clientX - drag.x;
            const dy = e.clientY - drag.y;
            if (!dragged.current && Math.hypot(dx, dy) <= DRAG_THRESHOLD) return;
            dragged.current = true;
            drag.$el.scrollLeft = drag.left - dx;
            drag.$el.scrollTop = drag.top - dy;
        };

        const onPointerUp = () => {
            drag = null;
        };

        /** Where a one-finger swipe began, and which ways the book could not scroll then. */
        let swipe: { x: number; y: number; atStart: boolean; atEnd: boolean } | null = null;

        const onTouchStart = (e: TouchEvent) => {
            const $scroller = pagedScroller($section);
            swipe = null;
            if (e.touches.length !== 1 || $section.dataset.mode !== 'book' || !$scroller) return;
            const { clientX: x, clientY: y } = e.touches[0];
            const max = $scroller.scrollWidth - $scroller.clientWidth;
            const atStart = $scroller.scrollLeft <= 0.5;
            swipe = { x, y, atStart, atEnd: $scroller.scrollLeft >= max - 1 };
        };

        const onTouchEnd = (e: TouchEvent) => {
            if (!swipe || e.touches.length > 0) return;
            const dx = e.changedTouches[0].clientX - swipe.x;
            const dy = e.changedTouches[0].clientY - swipe.y;
            const forward = dx < 0;
            const atEdge = forward ? swipe.atEnd : swipe.atStart;
            swipe = null;
            if (atEdge && Math.abs(dx) >= SWIPE_MIN_PX && Math.abs(dx) > Math.abs(dy) * 1.5) {
                turnPage(forward);
            }
        };

        const onDragStart = (e: DragEvent) => e.preventDefault();

        $section.addEventListener('wheel', onWheel, { passive: false });
        $section.addEventListener('pointerdown', onPointerDown);
        $section.addEventListener('dragstart', onDragStart);
        $section.addEventListener('touchstart', onTouchStart, { passive: true });
        $section.addEventListener('touchend', onTouchEnd);
        window.addEventListener('pointermove', onPointerMove);
        window.addEventListener('pointerup', onPointerUp);
        return () => {
            setPast(0, $moved);
            $section.removeEventListener('wheel', onWheel);
            $section.removeEventListener('pointerdown', onPointerDown);
            $section.removeEventListener('dragstart', onDragStart);
            $section.removeEventListener('touchstart', onTouchStart);
            $section.removeEventListener('touchend', onTouchEnd);
            window.removeEventListener('pointermove', onPointerMove);
            window.removeEventListener('pointerup', onPointerUp);
        };
    }, [pageRef, enabled, isRtl, turnPage]);

    /** Whether the click being handled ended a drag. */
    return dragged;
}
