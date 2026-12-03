import { folderPath, isDevicePath } from '@/lib/device-folder';
import { isOnDeviceServer } from '@/services/server-config.service';
import { useLibraryStore } from '@/stores/library.store';

export function useCanManageFolder(uid?: string): boolean {
    return useLibraryStore((s) => {
        const path = folderPath(s.groups, uid);
        return path === undefined ? !isOnDeviceServer() : !isDevicePath(path);
    });
}
