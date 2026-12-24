import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { RefObject } from 'react';
import { useUserPrefStore } from '../stores/userPref.store';
import { tapZone } from '../lib/reader-keys';
import { pagedScroller } from '../lib/paged';

const MIN_ZOOM = 0.5;
const MAX_ZOOM = 3;
const ZOOM_STEP = 0.1;
const PAGE_BASE_WIDTH = 900;
const ZOOM_PERSIST_MS = 300;

const maxZoomFor = (viewerWidth: number) =>
    window.matchMedia('(pointer: coarse)').matches
        ? MAX_ZOOM
        : Math.max(1, Math.floor(Math.min(MAX_ZOOM, viewerWidth / PAGE_BASE_WIDTH) * 100) / 100);

const clampZoom = (value: number, maxZoom: number) =>
    Math.min(maxZoom, Math.max(MIN_ZOOM, +value.toFixed(2)));

export function useReaderZoom(
    pageRef: RefObject<HTMLElement | null>,
    viewerRef: RefObject<HTMLElement | null>,
    readingMode: string,
) {
    const [initialZoom] = useState(() => useUserPrefStore.getState().getPref('zoom'));
    const zoomRef = useRef(initialZoom);
    const frameRef = useRef(0);
    const persistTimerRef = useRef<ReturnType<typeof setTimeout>>(undefined);

    const flushZoom = useCallback(() => {
        frameRef.current = 0;
        const $viewer = viewerRef.current;
        if (!$viewer) return;
        const $scroller = pageRef.current;
        const $activePage =
            $scroller && $scroller.dataset.mode !== 'vertical' && $scroller.clientWidth > 0
                ? pagedScroller($scroller)
                : null;
        const $target = $activePage ?? $scroller;
        const sign = $scroller?.dataset.rtl === undefined ? 1 : -1;
        const oldHeight = $target?.scrollHeight ?? 0;
        const oldWidth = $target?.scrollWidth ?? 0;
        const fractionY =
            $target && oldHeight > 0
                ? ($target.scrollTop + $target.clientHeight / 2) / oldHeight
                : null;
        const fractionX =
            $target && oldWidth > 0
                ? (sign * $target.scrollLeft + $target.clientWidth / 2) / oldWidth
                : null;
        $viewer.style.setProperty('--reader-zoom', String(zoomRef.current));
        if ($target && fractionY !== null) {
            $target.scrollTop = fractionY * $target.scrollHeight - $target.clientHeight / 2;
        }
        if ($target && fractionX !== null && $target.scrollWidth > $target.clientWidth) {
            $target.scrollLeft = sign * (fractionX * $target.scrollWidth - $target.clientWidth / 2);
        }
    }, [viewerRef, pageRef]);

    const applyZoom = useCallback(
        (value: number) => {
            if (value === zoomRef.current) return;
            zoomRef.current = value;
            if (!frameRef.current) frameRef.current = requestAnimationFrame(flushZoom);
        },
        [flushZoom],
    );

    const schedulePersistZoom = useCallback((value: number) => {
        clearTimeout(persistTimerRef.current);
        persistTimerRef.current = setTimeout(() => {
            persistTimerRef.current = undefined;
            useUserPrefStore.getState().setPref({ zoom: value });
        }, ZOOM_PERSIST_MS);
    }, []);

    useLayoutEffect(() => {
        viewerRef.current?.style.setProperty('--reader-zoom', String(zoomRef.current));
        return () => {
            cancelAnimationFrame(frameRef.current);
            if (persistTimerRef.current) {
                clearTimeout(persistTimerRef.current);
                useUserPrefStore.getState().setPref({ zoom: zoomRef.current });
            }
        };
    }, [viewerRef]);

    const currentMaxZoom = useCallback(() => {
        // Paged modes zoom relative to a page that already fits.
        if (pageRef.current?.dataset.mode !== 'vertical') return MAX_ZOOM;
        const width = pageRef.current.clientWidth;
        return width > 0 ? maxZoomFor(width) : MAX_ZOOM;
    }, [pageRef]);

    const clamp = useCallback(
        (value: number) => clampZoom(value, currentMaxZoom()),
        [currentMaxZoom],
    );

    const zoomIn = useCallback(() => {
        const next = clamp(zoomRef.current + ZOOM_STEP);
        applyZoom(next);
        schedulePersistZoom(next);
    }, [clamp, applyZoom, schedulePersistZoom]);

    const zoomOut = useCallback(() => {
        const next = clamp(zoomRef.current - ZOOM_STEP);
        applyZoom(next);
        schedulePersistZoom(next);
    }, [clamp, applyZoom, schedulePersistZoom]);

    const zoomReset = useCallback(() => {
        applyZoom(1);
        schedulePersistZoom(1);
    }, [applyZoom, schedulePersistZoom]);

    const onWheel = useCallback(
        (e: React.WheelEvent) => {
            if (!e.ctrlKey) return;
            // hijack the browser ctrl+wheel
            // pinch-zoom and drive our own page zoom instead
            e.preventDefault();
            if (e.deltaY < 0) zoomIn();
            else if (e.deltaY > 0) zoomOut();
        },
        [zoomIn, zoomOut],
    );

    useEffect(() => {
        function onKeydown(e: KeyboardEvent) {
            if (!e.ctrlKey) return;
            // hijack the browser page-zoom shortcuts and drive our own page zoom instead
            if (e.code === 'Equal' || e.code === 'NumpadAdd') {
                e.preventDefault();
                zoomIn();
            } else if (e.code === 'Minus' || e.code === 'NumpadSubtract') {
                e.preventDefault();
                zoomOut();
            } else if (e.code === 'Digit0' || e.code === 'Numpad0') {
                e.preventDefault();
                zoomReset();
            }
        }
        window.addEventListener('keydown', onKeydown);
        return () => window.removeEventListener('keydown', onKeydown);
    }, [zoomIn, zoomOut, zoomReset]);

    useEffect(() => {
        const fitZoom = () => {
            const limit = currentMaxZoom();
            if (zoomRef.current <= limit) return;
            applyZoom(limit);
            schedulePersistZoom(limit);
        };
        fitZoom();
        window.addEventListener('resize', fitZoom);
        return () => window.removeEventListener('resize', fitZoom);
    }, [currentMaxZoom, applyZoom, schedulePersistZoom, readingMode]);

    useEffect(() => {
        const $page = pageRef.current;
        if (!$page) return;

        const pointers = new Map<number, { x: number; y: number }>();
        let startDistance = 0;
        let startZoom = 1;
        let pinching = false;
        let usedTwoPointers = false;
        let lastTapTime = 0;
        let lastTapX = 0;
        let lastTapY = 0;

        const gap = () => {
            const points = Array.from(pointers.values());
            if (points.length < 2) return 0;
            return Math.hypot(points[0].x - points[1].x, points[0].y - points[1].y);
        };

        const settle = () => {
            if (pointers.size >= 2) return;
            if (pinching) schedulePersistZoom(zoomRef.current);
            pinching = false;
            startDistance = 0;
        };

        const onPointerDown = (e: PointerEvent) => {
            if (e.pointerType === 'mouse') return;
            pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
            if (pointers.size === 2) {
                usedTwoPointers = true;
                pinching = true;
                startDistance = gap();
                startZoom = zoomRef.current;
            }
        };

        const onPointerMove = (e: PointerEvent) => {
            if (!pointers.has(e.pointerId)) return;
            pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
            if (!pinching || pointers.size < 2) return;
            const current = gap();
            if (startDistance <= 0 || current <= 0) return;
            e.preventDefault();
            applyZoom(clamp(startZoom * (current / startDistance)));
        };

        const onPointerUp = (e: PointerEvent) => {
            const tracked = pointers.delete(e.pointerId);
            settle();
            const turnsPage =
                useUserPrefStore.getState().getPref('tapToTurn') &&
                $page.dataset.mode !== 'vertical' &&
                tapZone(e.clientX, window.innerWidth) !== 0;
            if (tracked && e.pointerType === 'touch' && !usedTwoPointers && !turnsPage) {
                const now = Date.now();
                const quick = now - lastTapTime < 300;
                const close = Math.hypot(e.clientX - lastTapX, e.clientY - lastTapY) < 24;
                if (quick && close) {
                    applyZoom(1);
                    schedulePersistZoom(1);
                    lastTapTime = 0;
                } else {
                    lastTapTime = now;
                    lastTapX = e.clientX;
                    lastTapY = e.clientY;
                }
            }
            if (pointers.size === 0) usedTwoPointers = false;
        };

        const onPointerCancel = (e: PointerEvent) => {
            pointers.delete(e.pointerId);
            settle();
            if (pointers.size === 0) usedTwoPointers = false;
        };

        $page.addEventListener('pointerdown', onPointerDown);
        $page.addEventListener('pointermove', onPointerMove, { passive: false });
        $page.addEventListener('pointerup', onPointerUp);
        $page.addEventListener('pointercancel', onPointerCancel);
        return () => {
            $page.removeEventListener('pointerdown', onPointerDown);
            $page.removeEventListener('pointermove', onPointerMove);
            $page.removeEventListener('pointerup', onPointerUp);
            $page.removeEventListener('pointercancel', onPointerCancel);
        };
    }, [pageRef, clamp, applyZoom, schedulePersistZoom]);

    return { onWheel, zoomReset };
}
