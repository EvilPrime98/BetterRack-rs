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
import { pagedScroller, stripPage } from '@/lib/paged';
import { ReaderBook } from '@/components/reader-book/reader-book';
import { useSpread } from '@/hooks/useSpread';
import { usePagedInput } from '@/hooks/usePagedInput';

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

    const readingMode = useUserPrefStore((s) => s.pref.readingMode);
    const isBook = readingMode === 'double-page';
    const fitWidth = useUserPrefStore((s) => s.pref.fitWidth);

    const { currentPage, isReady, goToPage } = useReaderPageTracking(uid, pages, viewerRef, isBook);
    const { spread, ratio } = useSpread(uid, pages.length, currentPage, isBook);
    // A spread counts as its last page, so that the final one finishes the comic.
    const shownPage = isBook ? spread[1] : currentPage;
    const activePage = useSettledValue(isReady ? currentPage : null, ACTIVE_PAGE_SETTLE_MS);

    const onPageRatio = useCallback((ratio: number) => {
        const $viewer = viewerRef.current;
        if ($viewer && !$viewer.style.getPropertyValue('--page-ratio')) {
            $viewer.style.setProperty('--page-ratio', String(ratio));
        }
    }, []);
    const { onWheel, zoomReset } = useReaderZoom(pageRef, viewerRef, readingMode);
    useReaderProgress(uid, pages, shownPage);

    const isHorizontal = readingMode === 'horizontal' || readingMode === 'horizontal-rtl';
    const isPaged = readingMode !== 'vertical';
    const isRtl = readingMode === 'horizontal-rtl';
    const tapToTurn = useUserPrefStore((s) => s.pref.tapToTurn);
    const sidesTurnPages = isPaged && tapToTurn;

    const onReadingModeChange = useCallback((mode: TReadingMode) => {
        useUserPrefStore.getState().setPref({ readingMode: mode });
    }, []);

    const [first, last] = spread;
    const turnPage = useCallback(
        (forward: boolean) => {
            const $section = pageRef.current;
            if (!$section) return false;
            let target = forward ? last + 1 : first - 1;
            if (!isBook) target = stripPage($section) + (forward ? 1 : -1);
            if (target < 1 || target > pages.length) return false;
            goToPage(target);
            // Land at the start of the page, or at its end when paging back.
            const $scroller = pagedScroller($section);
            $scroller?.scrollTo({ top: forward ? 0 : $scroller.scrollHeight, left: 0 });
            return true;
        },
        [isBook, first, last, pages.length, goToPage],
    );
    const goToEdge = useCallback(
        (edge: 'start' | 'end') => goToPage(edge === 'start' ? 1 : pages.length),
        [goToPage, pages.length],
    );
    useReaderKeys({ pageRef, isBook, turnPage, goToEdge });
    const dragged = usePagedInput({ pageRef, enabled: isPaged, isRtl, turnPage });

    const onFitWidthChange = useCallback(
        (fit: boolean) => {
            useUserPrefStore.getState().setPref({ fitWidth: fit });
            zoomReset();
            viewerRef.current?.scrollTo({ top: 0, left: 0 });
        },
        [zoomReset],
    );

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

    const [isHeaderVisible, setIsHeaderVisible] = useState(true);

    const toggleHeader = useCallback(() => {
        setIsHeaderVisible((visible) => !visible);
    }, []);

    const sideTapped = (e: React.MouseEvent) =>
        sidesTurnPages && (e.nativeEvent as PointerEvent).pointerType === 'touch'
            ? tapZone(e.clientX, window.innerWidth)
            : 0;

    const onPageClick = (e: React.MouseEvent) => {
        if (dragged.current) return;
        const side = sideTapped(e);
        if (side === 0) return toggleHeader();
        turnPage((isRtl ? -side : side) > 0);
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
    const next = numPages > 0 && shownPage === numPages;

    return (
        <section
            className={styles.page}
            data-mode={isBook ? 'book' : isHorizontal ? 'horizontal' : 'vertical'}
            data-rtl={isRtl ? '' : undefined}
            onWheel={onWheel}
            ref={pageRef}
        >
            <div className={`${styles.headerOverlay} ${isHeaderVisible ? '' : styles.hidden}`}>
                <ReaderPageHeader
                    title={title}
                    currentPage={shownPage}
                    totalPages={pages.length}
                    bookmarks={bookmarks}
                    isRefreshing={isRefreshing}
                    readingMode={readingMode}
                    onReadingModeChange={onReadingModeChange}
                    goToPage={goToPage}
                    goBack={goBack}
                    onRefresh={refreshComic}
                    onZoomReset={zoomReset}
                    fitWidth={fitWidth}
                    onFitWidthChange={onFitWidthChange}
                />
                <ReaderPageProgressBar currentPage={shownPage} totalPages={pages.length} />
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
                data-viewer
                type="button"
                aria-label="Toggle reader header"
                onClick={onPageClick}
                onDoubleClick={onPageDoubleClick}
            >
                {isBook && isReady ? (
                    <ReaderBook
                        key={uid}
                        uid={uid}
                        spread={spread}
                        total={numPages}
                        ratio={ratio}
                        fitWidth={fitWidth}
                    />
                ) : null}
                {Array.from({ length: isBook ? 0 : numPages }, (_, i) => i + 1).map((i) => (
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
