import styles from './comic-identifier.module.css';
import { useComicIdentStore } from '@/stores/comicIdent.store';
import { Loader } from '../loader/loader';

export function IdentifierDefaultContent({
    isSearching,
    search,
    site,
    error,
}: {
    isSearching: boolean;
    search: string;
    site: string;
    error: string;
}) {
    const itemUid = useComicIdentStore((s) => s.itemUid);

    const message =
        error ||
        (search.trim() ? 'No comics found' : `Start typing to search ${site} for item: ${itemUid}`);

    return (
        <div>
            <Loader visible={isSearching} label="Searching…" />

            <p className={styles.emptyState} style={{ display: !isSearching ? undefined : 'none' }}>
                {message}
            </p>
        </div>
    );
}
