import type { ILibraryGroup } from '../library.types';

export const isDevicePath = (path: string) => path.startsWith('/saf/');

export function folderPath(groups: ILibraryGroup[], uid?: string): string | undefined {
    const group = uid ? groups.find((g) => g.uid === uid) : groups[0];
    if (group) return group.path || group.entries[0]?.path;
    return groups.flatMap((g) => g.entries).find((e) => e.uid === uid)?.path;
}
