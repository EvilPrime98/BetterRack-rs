import { useEffect, useRef, useState, type SyntheticEvent } from 'react';
import styles from './store-card.module.css';
import { ImageGen } from '@/components/image-generic/image-generic';
import { NO_IMAGE_URL } from '@/data';
import type { IStorePost, TCardState } from '@/store.types';
import { BRButton } from '@/components/br-button/br-button';
import { BookmarkIcon } from '@/icons/bookmark.icon';
import { DownloadIcon } from '@/icons/download.icon';
import { useBookmarksStore } from '@/stores/bookmarks.store';
import { usePullListStore } from '@/stores/pullList.store';
import { useDownloadedStore } from '@/stores/downloaded.store';
import { useBookmarkActions } from '@/hooks/useBookmarkActions';
import { useStoreDownload } from '@/hooks/useStoreDownload';
import { postKey } from '@/lib/bookmarks';
import { matches } from '@/lib/pull-list';
import { ComicCard } from '@/components/comic-card/comic-card';
import { useLibraryStore } from '@/stores/library.store';
import { findEntryByPath } from '@/lib/downloaded';
import { ExternalLink } from '@/components/external-link/external-link';

export function StoreCard({ item }: { item: IStorePost }) {
    const path = useDownloadedStore((s) => (item.id != null ? s.paths.get(item.id) : undefined));
    const entry = useLibraryStore((s) => (path ? findEntryByPath(s.groups, path) : undefined));

    if (!entry) return <PlainStoreCard item={item} />;
    return (
        <ComicCard
            item={entry}
            forceCover
            coverOverlay={
                <div className={styles.libraryActions}>
                    <PullButton title={item.title} />
                    <DownloadMoreButton item={item} />
                </div>
            }
        />
    );
}

/** A post can offer several files, and how many is only known once its links are fetched. */
function DownloadMoreButton({ item }: { item: IStorePost }) {
    const { state, download } = useStoreDownload(item);
    const label = state.status === 'error' ? 'Retry download' : 'Download from store';

    return (
        <button
            type="button"
            className={[styles.moreBtn, state.status === 'error' ? styles.failed : '']
                .filter(Boolean)
                .join(' ')}
            title={label}
            aria-label={label}
            disabled={state.status === 'links-loading'}
            onClick={download}
        >
            <DownloadIcon size={14} />
        </button>
    );
}

function PullButton({ title }: { title: string }) {
    const followed = usePullListStore((s) => s.items.some((e) => matches(e, title)));

    return (
        <button
            type="button"
            className={[styles.pullBtn, followed ? styles.marked : ''].filter(Boolean).join(' ')}
            aria-pressed={followed}
            aria-label={followed ? 'Remove from pull list' : 'Add to pull list'}
            onClick={() => usePullListStore.getState().toggle(title)}
        >
            {followed ? '✓ Pull list' : '+ Pull list'}
        </button>
    );
}

function PlainStoreCard({ item }: { item: IStorePost }) {
    const { toggle: toggleBookmark } = useBookmarkActions();
    const bookmarked = useBookmarksStore((s) => s.items.some((b) => b.key === postKey(item)));
    const downloaded = useDownloadedStore((s) => item.id != null && s.ids.has(item.id));

    const { state, download } = useStoreDownload(item);
    const [coverLoaded, setCoverLoaded] = useState(false);
    const lastRenderable = useRef<TCardState>(state);
    const displayState = state.status === 'links-loading' ? lastRenderable.current : state;

    function onCoverLoad() {
        setCoverLoaded(true);
    }

    function onCoverError(e: SyntheticEvent<HTMLImageElement>) {
        const $img = e.currentTarget;
        if ($img.src === NO_IMAGE_URL) {
            setCoverLoaded(true);
            return;
        }
        $img.src = NO_IMAGE_URL;
    }

    function renderAction(curr: TCardState) {
        if (curr.status === 'idle') {
            return (
                <BRButton text="" onClick={download} variant="classic">
                    <span>{downloaded ? '✓ Downloaded' : 'Download'}</span>
                </BRButton>
            );
        }

        if (curr.status === 'error') {
            return (
                <BRButton text="" variant="classic" className={styles.retryBtn} onClick={download}>
                    <span>Retry</span>
                </BRButton>
            );
        }

        return null;
    }

    useEffect(() => {
        if (state.status !== 'links-loading') {
            lastRenderable.current = state;
        }
    }, [state]);

    return (
        <article className={styles.storeCard}>
            <div
                className={[styles.cover, coverLoaded ? styles.loaded : '']
                    .filter(Boolean)
                    .join(' ')}
            >
                <ImageGen
                    src={item.thumbnailUrl || NO_IMAGE_URL}
                    alt={item.title}
                    title={item.title}
                    onLoad={onCoverLoad}
                    onError={onCoverError}
                />

                {downloaded && (
                    <span
                        className={styles.downloadedBadge}
                        title="Downloaded"
                        aria-label="Downloaded"
                    >
                        ✓
                    </span>
                )}

                <button
                    type="button"
                    className={[styles.bookmarkBtn, bookmarked ? styles.marked : '']
                        .filter(Boolean)
                        .join(' ')}
                    aria-pressed={bookmarked}
                    aria-label={bookmarked ? 'Remove bookmark' : 'Bookmark this post'}
                    onClick={() => toggleBookmark(item)}
                >
                    <BookmarkIcon size={18} />
                </button>

                <PullButton title={item.title} />
            </div>

            <div className={styles.details}>
                <ExternalLink href={item.link}>
                    <p className={styles.title} title={item.title}>
                        {item.title}
                    </p>
                </ExternalLink>

                {item.uploadDate && (
                    <p className={styles.date}>{new Date(item.uploadDate).toLocaleDateString()}</p>
                )}

                <div className={styles.action}>{renderAction(displayState)}</div>
            </div>
        </article>
    );
}
