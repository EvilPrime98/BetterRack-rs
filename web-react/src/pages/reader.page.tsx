import { useCallback, useEffect, useEffectEvent, useLayoutEffect, useRef, useState } from 'react';
import { useParams } from 'react-router-dom';
import { toggleFullscreen } from '@/services/fullscreen.service';
import { setImmersiveMode } from '@/services/immersive.service';
import styles from './reader.page.module.css';
import { RENDER_AHEAD, RENDER_BEHIND } from '../utils/reader.page.utils';
import { ImageElement } from '@/components/reader-page-image/reader-page-image';
import { ReaderPageHeader } from '@/components/reader-page-header/reader-page-header';
import { ReaderPageProgressBar } from '@/components/reader-page-progress-bar/reader-page-progress-bar';
import { useDocumentTitleStore } from '@/stores/documentTitle.store';
import { ReaderNext } from '@/components/reader-next/reader-next';
import { useReaderNavigation } from '@/hooks/useReaderNavigation';
import { useComicPages } from '@/hooks/useComicPages';
import { useReaderPageTracking } from '@/hooks/useReaderPageTracking';
import { useReaderProgress } from '@/hooks/useReaderProgress';
import { useReaderZoom } from '@/hooks/useReaderZoom';
import { BRButton } from '@/components/br-button/br-button';
import { useUserPrefStore } from '@/stores/userPref.store';
import type { TReadingMode } from '@/stores/userPref.store';
import { useReaderKeys } from '@/hooks/useReaderKeys';
import { useSettledValue } from '@/hooks/useSettledValue';
import { tapZone } from '@/lib/reader-keys';

const ACTIVE_PAGE_SETTLE_MS = 150;

export function ReaderPage() {
    //hooks
    const { uid } = useParams<{ uid: string }>();
    const setTitle = useDocumentTitleStore((s) => s.setTitle);
    const { navigate, goBack } = useReaderNavigation();
    const { pages, title, isLoading, hasError, bookmarks, isRefreshing, loadPages, refreshComic } =
        useComicPages(uid);

    //refs
    const viewerRef = useRef<HTMLButtonElement>(null);
    const pageRef = useRef<HTMLElement>(null);

    const { currentPage, isReady, goToPage } = useReaderPageTracking(uid, pages, viewerRef);
    const activePage = useSettledValue(isReady ? currentPage : null, ACTIVE_PAGE_SETTLE_MS);

    const onPageRatio = useCallback((ratio: number) => {
        const $viewer = viewerRef.current;
        if ($viewer && !$viewer.style.getPropertyValue('--page-ratio')) {
            $viewer.style.setProperty('--page-ratio', String(ratio));
        }
    }, []);
    const { onWheel, zoomReset } = useReaderZoom(pageRef, viewerRef);
    useReaderProgress(uid, pages, currentPage);

    useReaderKeys({ pageRef });

    const readingMode = useUserPrefStore((s) => s.pref.readingMode);
    const isHorizontal = readingMode !== 'vertical';
    const isRtl = readingMode === 'horizontal-rtl';
    const tapToTurn = useUserPrefStore((s) => s.pref.tapToTurn);
    const sidesTurnPages = isHorizontal && tapToTurn;

    const onReadingModeChange = useCallback((mode: TReadingMode) => {
        useUserPrefStore.getState().setPref({ readingMode: mode });
    }, []);

    const alignCurrentPage = useEffectEvent((block: ScrollLogicalPosition) => {
        goToPage(currentPage, block);
    });
    useLayoutEffect(() => {
        alignCurrentPage('start');
    }, [readingMode]);

    useEffect(() => {
        if (!isHorizontal) return;
        const realign = () => alignCurrentPage('nearest');
        window.addEventListener('resize', realign);
        return () => window.removeEventListener('resize', realign);
    }, [isHorizontal]);

    const onPageWheel = useCallback(
        (e: React.WheelEvent) => {
            onWheel(e);
            if (!isHorizontal || e.ctrlKey || Math.abs(e.deltaY) <= Math.abs(e.deltaX)) return;
            const $figure = (e.target as HTMLElement).closest('figure');
            if (!$figure) return;
            const canScrollY =
                e.deltaY < 0
                    ? $figure.scrollTop > 0
                    : $figure.scrollTop + $figure.clientHeight < $figure.scrollHeight - 1;
            if (!canScrollY) pageRef.current?.scrollBy({ left: isRtl ? -e.deltaY : e.deltaY });
        },
        [onWheel, isHorizontal, isRtl],
    );

    const [isHeaderVisible, setIsHeaderVisible] = useState(true);

    const toggleHeader = useCallback(() => {
        setIsHeaderVisible((visible) => !visible);
    }, []);

    const sideTapped = (e: React.MouseEvent) =>
        sidesTurnPages && (e.nativeEvent as PointerEvent).pointerType === 'touch'
            ? tapZone(e.clientX, window.innerWidth)
            : 0;

    const onPageClick = (e: React.MouseEvent) => {
        const side = sideTapped(e);
        if (side === 0) return toggleHeader();
        const $strip = pageRef.current!;
        const shown = Math.round(Math.abs($strip.scrollLeft) / $strip.clientWidth) + 1;
        const target = shown + (isRtl ? -side : side);
        if (target >= 1 && target <= pages.length) goToPage(target);
    };

    const onPageDoubleClick = (e: React.MouseEvent) => {
        if (sidesTurnPages && tapZone(e.clientX, window.innerWidth) !== 0) return;
        toggleFullscreen();
    };

    useEffect(() => {
        setImmersiveMode(true);
        return () => setImmersiveMode(false);
    }, []);

    useEffect(() => {
        setTitle('Reader');
    }, [setTitle]);

    if (!uid) return null;

    const numPages = pages.length;
    const next = numPages > 0 && currentPage === numPages;

    return (
        <section
            className={styles.page}
            data-mode={isHorizontal ? 'horizontal' : 'vertical'}
            data-rtl={isRtl ? '' : undefined}
            onWheel={onPageWheel}
            ref={pageRef}
        >
            <div className={`${styles.headerOverlay} ${isHeaderVisible ? '' : styles.hidden}`}>
                <ReaderPageHeader
                    title={title}
                    currentPage={currentPage}
                    totalPages={pages.length}
                    bookmarks={bookmarks}
                    isRefreshing={isRefreshing}
                    readingMode={readingMode}
                    onReadingModeChange={onReadingModeChange}
                    goToPage={goToPage}
                    goBack={goBack}
                    onRefresh={refreshComic}
                    onZoomReset={zoomReset}
                />
                <ReaderPageProgressBar currentPage={currentPage} totalPages={pages.length} />
            </div>

            <div className={styles.state} style={{ display: isLoading ? undefined : 'none' }}>
                <p>Loading pages…</p>
            </div>

            <div className={styles.state} style={{ display: hasError ? undefined : 'none' }}>
                <p>Something went wrong while loading this comic.</p>
                <BRButton text="Retry" onClick={loadPages} />
            </div>

            <button
                className={styles.viewer}
                ref={viewerRef}
                type="button"
                aria-label="Toggle reader header"
                onClick={onPageClick}
                onDoubleClick={onPageDoubleClick}
            >
                {Array.from({ length: numPages }, (_, i) => i + 1).map((i) => (
                    <ImageElement
                        key={i}
                        uid={uid}
                        ind={i}
                        total={numPages}
                        active={
                            activePage !== null &&
                            i >= activePage - RENDER_BEHIND &&
                            i <= activePage + RENDER_AHEAD
                        }
                        onRatio={onPageRatio}
                    />
                ))}
            </button>

            {next ? <ReaderNext uid={uid} navigate={navigate} /> : null}
        </section>
    );
}
