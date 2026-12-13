import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Link } from 'react-router-dom';
import styles from './sidebar.module.css';
import { useSidebarStore } from '@/stores/sidebar.store';
import { useLibraryStore } from '@/stores/library.store';
import { useIsDesktop } from '@/hooks/useIsDesktop';
import { SideBarGroup } from './sidebar-group';
import { RefreshLibraryButton } from './refresh-button';
import { SidebarSearch } from './sidebar-search';
import { Footer } from '@/components/footer/footer';
import { PinIcon } from '@/icons/pin.icon';
import { GearIcon } from '@/icons/gear.icon';
import { WandIcon } from '@/icons/wand.icon';
import { ShopIcon } from '@/icons/shop.icon';
import { DownloadIcon } from '@/icons/download.icon';
import { BookmarkIcon } from '@/icons/bookmark.icon';
import { BookOpenIcon } from '@/icons/book-open.icon';
import { SeriesList } from './series-list';
import { BRButton } from '@/components/br-button/br-button';
import type { TLibraryStructure } from '@/services/library.service';

const STRUCTURE_OPTIONS: { value: TLibraryStructure; label: string }[] = [
    { value: 'folders', label: 'Folders' },
    { value: 'series', label: 'Series' },
];

function PinButton() {
    const isPinned = useSidebarStore((s) => s.isPinned);
    const setIsPinned = useSidebarStore((s) => s.setIsPinned);
    const label = isPinned ? 'Unpin sidebar' : 'Pin sidebar';

    return (
        <button
            type="button"
            className={styles.button}
            aria-label={label}
            aria-pressed={isPinned}
            title={label}
            onClick={() => setIsPinned(!isPinned)}
        >
            <PinIcon
                size={18}
                filled={isPinned}
                color={isPinned ? '#fff' : '#c7c7c7'}
                rotate={90}
            />
        </button>
    );
}

function LibraryList({ isHidden, isLoading }: { isHidden: boolean; isLoading: boolean }) {
    const groups = useLibraryStore((s) => s.groups);
    const structure = useLibraryStore((s) => s.structure);

    if (!groups.length) {
        return (
            <p className={styles.emptyState}>
                {isLoading ? 'Loading library…' : 'No folders found'}
            </p>
        );
    }
    if (structure === 'series') return <SeriesList groups={groups} isHidden={isHidden} />;
    return groups.map((group) => <SideBarGroup key={group.uid} group={group} />);
}

function Fold({ folded, children }: { folded: boolean; children: ReactNode }) {
    return (
        <div
            className={[styles.fold, folded ? styles.folded : ''].filter(Boolean).join(' ')}
            inert={folded}
        >
            <div className={styles.foldInner}>{children}</div>
        </div>
    );
}

export function SideBar() {
    const asideRef = useRef<HTMLElement>(null);
    const isExpanded = useSidebarStore((s) => s.isExpanded);
    const setIsExpanded = useSidebarStore((s) => s.setIsExpanded);
    const isCollapsed = useSidebarStore((s) => s.isCollapsed);
    const isCompact = useSidebarStore((s) => s.isCompact);
    const setIsCompact = useSidebarStore((s) => s.setIsCompact);
    const fetchLibrary = useLibraryStore((s) => s.fetchLibrary);
    const structure = useLibraryStore((s) => s.structure);
    const setStructure = useLibraryStore((s) => s.setStructure);
    const [isLoading, setIsLoading] = useState(false);
    const isDesktop = useIsDesktop();

    const isPinned = useSidebarStore((s) => s.isPinned);
    const isDocked = isDesktop && isPinned;
    const isHidden = isDocked ? isCollapsed : !isExpanded;

    function closeSidebar() {
        setIsExpanded(false);
    }

    useEffect(() => {
        setIsLoading(true);
        fetchLibrary().finally(() => setIsLoading(false));
    }, [fetchLibrary]);

    useEffect(() => {
        function onKeydown(event: KeyboardEvent) {
            if (event.key === 'Escape') setIsExpanded(false);
        }
        document.addEventListener('keydown', onKeydown);
        return () => document.removeEventListener('keydown', onKeydown);
    }, [setIsExpanded]);

    useEffect(() => {
        const $aside = asideRef.current;
        if (!$aside) return;
        if (!isHidden) {
            $aside.removeAttribute('inert');
        } else {
            if ($aside.contains(document.activeElement)) {
                (document.activeElement as HTMLElement).blur();
            }
            $aside.setAttribute('inert', '');
        }
    }, [isHidden]);

    return (
        <div>
            <div
                className={[styles.backdrop, !isDocked && isExpanded ? styles.visible : '']
                    .filter(Boolean)
                    .join(' ')}
                onClick={closeSidebar}
                aria-hidden="true"
            />

            <aside
                ref={asideRef}
                role="navigation"
                aria-label="Library folders"
                className={[
                    styles.sideBar,
                    isExpanded ? styles.expanded : '',
                    isDocked ? styles.pinned : '',
                    isCollapsed ? styles.collapsed : '',
                ]
                    .filter(Boolean)
                    .join(' ')}
            >
                <div className={styles.topBar}>
                    <BRButton
                        text={isCompact ? 'Show more' : 'Show less'}
                        variant="ghost"
                        className={styles.toggleButton}
                        aria-expanded={!isCompact}
                        onClick={() => setIsCompact(!isCompact)}
                    />
                    {isDesktop && <PinButton />}
                </div>

                <div className={styles.nav}>
                    <Fold folded={isCompact}>
                        <div className={styles.section}>
                            <span className={styles.sectionTitle}>User</span>
                            <Link to="/settings" className={styles.item} onClick={closeSidebar}>
                                <GearIcon size={16} />
                                <span>Settings</span>
                            </Link>
                            <Link to="/oracle" className={styles.item} onClick={closeSidebar}>
                                <WandIcon size={16} />
                                <span>Oracle</span>
                            </Link>
                        </div>

                        <div className={styles.section}>
                            <span className={styles.sectionTitle}>Store</span>
                            <Link to="/store" className={styles.item} onClick={closeSidebar}>
                                <ShopIcon size={16} />
                                <span>Store</span>
                            </Link>
                            <Link
                                to="/store/pull-list"
                                className={styles.item}
                                onClick={closeSidebar}
                            >
                                <BookmarkIcon size={16} />
                                <span>Pull list</span>
                            </Link>
                            <Link
                                to="/store/downloads"
                                className={styles.item}
                                onClick={closeSidebar}
                            >
                                <DownloadIcon size={16} />
                                <span>Downloads</span>
                            </Link>
                        </div>

                        <div className={styles.section}>
                            <span className={styles.sectionTitle}>Browse</span>
                            <Link to="/new" className={styles.item} onClick={closeSidebar}>
                                <BookmarkIcon size={16} />
                                <span>Recently added</span>
                            </Link>
                            <Link to="/reading" className={styles.item} onClick={closeSidebar}>
                                <BookOpenIcon size={16} />
                                <span>Keep reading</span>
                            </Link>
                        </div>
                    </Fold>
                </div>

                <div className={styles.library}>
                    <div className={styles.libraryHeader}>
                        <span className={styles.sectionTitle}>Library</span>
                        <div className={styles.structureSwitch} role="group" aria-label="Group by">
                            {STRUCTURE_OPTIONS.map(({ value, label }) => (
                                <button
                                    key={value}
                                    type="button"
                                    className={styles.structureOption}
                                    aria-pressed={value === structure}
                                    onClick={() => setStructure(value)}
                                >
                                    {label}
                                </button>
                            ))}
                        </div>
                    </div>

                    <Fold folded={isCompact}>
                        <SidebarSearch />
                    </Fold>

                    <nav className={styles.list}>
                        <LibraryList isHidden={isHidden} isLoading={isLoading} />
                    </nav>
                </div>

                <Fold folded={isCompact}>
                    <RefreshLibraryButton />
                    <Footer />
                </Fold>
            </aside>
        </div>
    );
}
