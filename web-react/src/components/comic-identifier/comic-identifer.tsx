import { useEffect, useRef, useState } from 'react';
import type { WikiComic } from 'better-wiki';
import styles from './comic-identifier.module.css';
import { SearchIcon } from '../../icons/search.icon';
import { CloseIcon } from '../../icons/close.icon';
import { SuggestionCard } from './suggestion-card';
import { IdentifierDefaultContent } from './default-content';
import { useComicIdentStore } from '@/stores/comicIdent.store';
import { fetchComics } from '../../services/wiki.service';
import { CrButton } from '../cr-button/cr-button';
import { useLibraryStore } from '@/stores/library.store';
import { useConfirmModalStore } from '@/stores/confirmModal.store';
import { useModalDialog } from '@/hooks/useModalDialog';
import { useSettingsStore } from '@/stores/settings.store';
import { fetchMetronComics } from '@/services/metron.service';
import type { TIdentifySource } from '@/settings.types';
import { ComicInfoPreview } from './comic-info-preview';

const DEBOUNCING_DELAY = 500;
const METRON_DEBOUNCING_DELAY = 900;

const SOURCE_TABS: { value: TIdentifySource; label: string }[] = [
    { value: 'wiki', label: 'Wiki' },
    { value: 'metron', label: 'Metron' },
    { value: 'comicinfo', label: 'ComicInfo' },
];

export function ComicIdentifier() {
    const isVisible = useComicIdentStore((s) => s.isVisible);
    const itemUid = useComicIdentStore((s) => s.itemUid);
    const defaultSource = useSettingsStore((s) => s.settings.identifySource);

    const [tab, setTab] = useState<TIdentifySource>(defaultSource);
    const [error, setError] = useState('');

    const [search, setSearch] = useState('');
    const [suggestions, setSuggestions] = useState<WikiComic[]>([]);
    const [isSearching, setIsSearching] = useState(false);

    const inputRef = useRef<HTMLInputElement>(null);

    const close = () => useComicIdentStore.getState().setIsVisible(false);

    const selectTab = (next: TIdentifySource) => {
        if (next === tab) return;
        setTab(next);
        setSuggestions([]);
        setError('');
    };

    const [wasVisible, setWasVisible] = useState(isVisible);
    if (isVisible !== wasVisible) {
        setWasVisible(isVisible);
        if (isVisible) selectTab(defaultSource);
    }

    const onUnidentify = async () => {
        const confirmed = await useConfirmModalStore.getState().confirmDialog({
            title: 'Un-identify comic?',
            message: 'This will remove the identified metadata for this comic.',
            confirmLabel: 'Un-identify',
        });
        if (!confirmed) return;
        const itemUid = useComicIdentStore.getState().itemUid;
        await useLibraryStore.getState().unidentifyFile(itemUid);
        useComicIdentStore.getState().setLastUnidentified({ uid: itemUid });
        close();
    };

    useEffect(() => {
        setError('');
        if (!search.trim() || tab === 'comicinfo') {
            setSuggestions([]);
            setIsSearching(false);
            return;
        }

        let cancelled = false;

        const timeoutId = setTimeout(
            async () => {
                setIsSearching(true);
                try {
                    const comics =
                        tab === 'metron'
                            ? await fetchMetronComics(search)
                            : await fetchComics(search, 120);
                    if (cancelled) return;
                    setSuggestions(comics);
                } catch (e) {
                    if (cancelled) return;
                    setSuggestions([]);
                    setError(e instanceof Error ? e.message : 'The search failed.');
                }
                setIsSearching(false);
            },
            tab === 'metron' ? METRON_DEBOUNCING_DELAY : DEBOUNCING_DELAY,
        );

        return () => {
            cancelled = true;
            clearTimeout(timeoutId);
        };
    }, [search, tab]);

    useEffect(() => {
        inputRef.current?.focus();
    }, []);

    const dialogProps = useModalDialog(isVisible, close);

    return (
        <dialog className={styles.overlay} {...dialogProps} aria-label="Search comics">
            <button
                type="button"
                className={styles.backdrop}
                tabIndex={-1}
                aria-label="Close dialog"
                onClick={close}
            />

            <div className={styles.modal}>
                <div className={styles.searchBar}>
                    <SearchIcon size={16} color="#8f8f8f" />

                    <input
                        ref={inputRef}
                        type="text"
                        placeholder="Search a comic.."
                        aria-label="Search a comic"
                        value={search}
                        disabled={tab === 'comicinfo'}
                        onChange={(e) => setSearch(e.currentTarget.value)}
                    />

                    <CrButton
                        text="Unidentify"
                        variant="red"
                        className={styles.unidentifyButton}
                        aria-label="Un-identify this comic"
                        onClick={onUnidentify}
                    />

                    <button
                        type="button"
                        className={styles.closeButton}
                        aria-label="Close search"
                        onClick={close}
                    >
                        <CloseIcon size={14} />
                    </button>
                </div>

                <div className={styles.tabs} role="tablist" aria-label="Identification source">
                    {SOURCE_TABS.map(({ value, label }) => (
                        <button
                            key={value}
                            type="button"
                            role="tab"
                            aria-selected={tab === value}
                            className={styles.tab}
                            onClick={() => selectTab(value)}
                        >
                            {label}
                        </button>
                    ))}
                </div>

                {tab === 'comicinfo' ? (
                    isVisible && <ComicInfoPreview uid={itemUid} />
                ) : (
                    <section className={styles.suggestions}>
                        {suggestions.length > 0 ? (
                            suggestions.map((s) => (
                                <SuggestionCard key={s.pageId} comic={s} source={tab} />
                            ))
                        ) : (
                            <IdentifierDefaultContent
                                search={search}
                                isSearching={isSearching}
                                site={tab === 'metron' ? 'Metron' : 'the wiki'}
                                error={error}
                            />
                        )}
                    </section>
                )}
            </div>
        </dialog>
    );
}
