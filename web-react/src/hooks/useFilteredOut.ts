import { matchesReadFilter, useReadTypesContext } from '@/context/ReadTypesContext.hooks';
import { useComicCacheStore } from '@/stores/comicCache.store';
import type { ILibraryResponseItem } from '@/library.types';

export function useFilteredOut(items: ILibraryResponseItem[]): boolean {
    const { type: readFilter } = useReadTypesContext();
    return useComicCacheStore(
        (s) =>
            items.length > 0 &&
            !items.some(
                (item) =>
                    item.did || matchesReadFilter(readFilter, s.cache[item.uid]?.readPer || 0),
            ),
    );
}
