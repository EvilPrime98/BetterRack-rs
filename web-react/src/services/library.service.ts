import type { WikiComic } from 'better-wiki';
import type {
    IReadResponse,
    IBookmarksResponse,
    ILibraryGroup,
    ILibraryPage,
    ILibraryRefreshResponse,
    TIdentification,
    TIdentifyLibraryStatus,
    IReadingResponse,
    IRecentlyAddedResponse,
} from '../library.types';
import { API_URL, authHeaders } from './server-config.service';
import { invalidateDirectories } from './fs.service';

export { API_URL };

export type TLibraryStructure = 'folders' | 'series';

export async function getLibrary(
    structure: TLibraryStructure = 'folders',
): Promise<ILibraryGroup[]> {
    const endpoint = structure === 'series' ? '/api/library/by-series' : '/api/library';
    const merged = new Map<string, ILibraryGroup>();
    let offset = 0;

    for (;;) {
        const response = await fetch(`${API_URL}${endpoint}?offset=${offset}`, {
            headers: authHeaders(),
        });
        const page = await response.json();
        if (!response.ok)
            throw new Error((page as { message?: string })?.message || 'Failed to load library.');

        const { groups, hasMore, limit } = page as ILibraryPage;

        for (const group of groups) {
            const existing = merged.get(group.uid);
            if (!existing) {
                merged.set(group.uid, { ...group, entries: [...group.entries] });
                continue;
            }
            const seen = new Set(existing.entries.map((entry) => entry.uid));
            for (const entry of group.entries) {
                if (!seen.has(entry.uid)) existing.entries.push(entry);
            }
        }

        if (!hasMore) break;
        offset += limit;
    }

    return [...merged.values()];
}

export async function getRecentlyAdded(windowHours?: number): Promise<IRecentlyAddedResponse> {
    const query =
        typeof windowHours === 'number' && windowHours > 0
            ? `?${new URLSearchParams({ windowHours: String(windowHours) })}`
            : '';
    const response = await fetch(`${API_URL}/api/library/recent${query}`, {
        headers: authHeaders(),
    });
    const data = await response.json();
    if (!response.ok)
        throw new Error(
            (data as { message?: string })?.message || 'Failed to load recently added comics.',
        );
    return data as IRecentlyAddedResponse;
}

export async function getReading(): Promise<IReadingResponse> {
    const response = await fetch(`${API_URL}/api/library/reading`, { headers: authHeaders() });
    const data = await response.json();
    if (!response.ok)
        throw new Error(
            (data as { message?: string })?.message || 'Failed to load comics in progress.',
        );
    return data as IReadingResponse;
}

export async function refreshLibrary(): Promise<ILibraryRefreshResponse> {
    const response = await fetch(`${API_URL}/api/library/refresh`, { headers: authHeaders() });
    const data: ILibraryRefreshResponse = await response.json();
    if (!response.ok) throw new Error(data.message);
    return data;
}

export async function reader({ uid }: { uid: string }) {
    const response = await fetch(`${API_URL}/read/${uid}`, { headers: authHeaders() });
    const data: IReadResponse = await response.json();
    if (!response.ok) throw new Error(data.message);
    return { pages: data.pages, title: data.title };
}

export async function readerBookmarks({ uid }: { uid: string }) {
    const response = await fetch(`${API_URL}/read/${uid}/bookmarks`, {
        cache: 'no-store',
        headers: authHeaders(),
    });
    const data: IBookmarksResponse = await response.json();
    if (!response.ok) throw new Error(data.message);
    return data.bookmarks;
}

export async function readerRefresh({ uid }: { uid: string }) {
    const response = await fetch(`${API_URL}/read/${uid}/refresh`, {
        cache: 'no-store',
        headers: authHeaders(),
    });
    const data: IReadResponse = await response.json();
    if (!response.ok) throw new Error(data.message);
    return data.pages;
}

export async function deleteFile(fileUid: string): Promise<ILibraryRefreshResponse> {
    const response = await fetch(`${API_URL}/api/library/file`, {
        method: 'DELETE',
        headers: { 'Content-Type': 'application/json', ...authHeaders() },
        body: JSON.stringify({ fileUid }),
    });
    const data: ILibraryRefreshResponse = await response.json();
    if (!response.ok) throw new Error(data.message);
    return data;
}

export async function deleteFolder(folderUid: string): Promise<ILibraryRefreshResponse> {
    const response = await fetch(`${API_URL}/api/library/folder`, {
        method: 'DELETE',
        headers: { 'Content-Type': 'application/json', ...authHeaders() },
        body: JSON.stringify({ folderUid }),
    });
    const data: ILibraryRefreshResponse = await response.json();
    if (!response.ok) throw new Error(data.message);
    invalidateDirectories();
    return data;
}

export async function createFolder(
    folderName: string,
    parentFolderUid?: string,
): Promise<ILibraryRefreshResponse> {
    const response = await fetch(`${API_URL}/api/library/folder`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', ...authHeaders() },
        body: JSON.stringify({ folderName, parentFolderUid }),
    });
    const data: ILibraryRefreshResponse = await response.json();
    if (!response.ok) throw new Error(data.message);
    invalidateDirectories();
    return data;
}

export async function flattenFolder(folderUid?: string): Promise<ILibraryRefreshResponse> {
    const response = await fetch(`${API_URL}/api/library/folder/flatten`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', ...authHeaders() },
        body: JSON.stringify({ folderUid }),
    });
    const data: ILibraryRefreshResponse = await response.json();
    if (!response.ok) throw new Error(data.message);
    invalidateDirectories();
    return data;
}

export async function identifyLibraryEntry(uid: string): Promise<TIdentification> {
    const response = await fetch(`${API_URL}/api/library/${uid}/identify`, {
        headers: authHeaders(),
    });
    const data = await response.json();
    if (!response.ok) throw new Error(data.message);
    return data;
}

export async function reidentifyFile(uid: string): Promise<TIdentification> {
    const response = await fetch(`${API_URL}/api/library/${uid}/identify/reset`, {
        method: 'POST',
        headers: authHeaders(),
    });
    const data = await response.json();
    if (!response.ok) throw new Error(data.message);
    return data;
}

export async function unidentifyFile(fileUid: string): Promise<ILibraryRefreshResponse> {
    const response = await fetch(`${API_URL}/api/library/file/unidentify`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', ...authHeaders() },
        body: JSON.stringify({ fileUid }),
    });
    const data: ILibraryRefreshResponse = await response.json();
    if (!response.ok) throw new Error(data.message);
    return data;
}

export async function commitIdentifyFile(
    fileUid: string,
    comic: WikiComic,
): Promise<ILibraryRefreshResponse> {
    const response = await fetch(`${API_URL}/api/library/file/identify`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', ...authHeaders() },
        body: JSON.stringify({ fileUid, comic }),
    });
    const data: ILibraryRefreshResponse = await response.json();
    if (!response.ok) throw new Error(data.message);
    return data;
}

export async function commitIdentifyFrom(
    fileUid: string,
    source: 'comicinfo' | 'metron',
    id?: number,
): Promise<WikiComic> {
    const response = await fetch(`${API_URL}/api/library/file/identify`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', ...authHeaders() },
        body: JSON.stringify({ fileUid, source, id }),
    });
    const data = await response.json();
    if (!response.ok) throw new Error(data.message);
    return data.comic;
}

export async function getComicInfo(uid: string): Promise<WikiComic | null> {
    const response = await fetch(`${API_URL}/api/library/${uid}/comicinfo`, {
        headers: authHeaders(),
    });
    const data = await response.json();
    if (!response.ok) throw new Error(data.message);
    return data.comic;
}

export async function reidentifyAllLibrary(): Promise<{ error: boolean; message: string }> {
    const response = await fetch(`${API_URL}/api/library/identify/reset-all`, {
        method: 'POST',
        headers: authHeaders(),
    });
    const data = await response.json();
    if (!response.ok) throw new Error(data.message);
    return data;
}

export async function startIdentifyLibrary(): Promise<TIdentifyLibraryStatus> {
    const response = await fetch(`${API_URL}/api/library/identify/all`, {
        method: 'POST',
        headers: authHeaders(),
    });
    const data = await response.json();
    if (!response.ok) throw new Error(data.message ?? 'Failed to start library identification.');
    return data;
}

export async function getIdentifyLibraryStatus(): Promise<TIdentifyLibraryStatus> {
    const response = await fetch(`${API_URL}/api/library/identify/all`, {
        cache: 'no-store',
        headers: authHeaders(),
    });
    const data = await response.json();
    if (!response.ok) throw new Error(data.message ?? 'Failed to read identification status.');
    return data;
}

export async function moveFile(
    fileUid: string,
    targetFolderUid?: string,
): Promise<ILibraryRefreshResponse> {
    const response = await fetch(`${API_URL}/api/library/file/move`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', ...authHeaders() },
        body: JSON.stringify({ fileUid, targetFolderUid }),
    });
    const data: ILibraryRefreshResponse = await response.json();
    if (!response.ok) throw new Error(data.message);
    invalidateDirectories();
    return data;
}

export async function retryThumbnail(uid: string): Promise<void> {
    const response = await fetch(`${API_URL}/api/thumbnail/${uid}/retry`, {
        method: 'POST',
        headers: authHeaders(),
    });
    if (!response.ok) {
        const data: { message?: string } = await response.json().catch(() => ({}));
        throw new Error(data.message ?? 'Thumbnail generation failed.');
    }
}
