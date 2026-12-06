import { Directory, Filesystem } from '@capacitor/filesystem';
import { invoke } from '@tauri-apps/api/core';
import {
    API_URL,
    authHeaders,
    isAndroidPlatform,
    isTauriPlatform,
    withAuthQuery,
} from './server-config.service';

const ANDROID_FOLDER = 'BetterRack';

function streamUrl(uid: string): string {
    return `${API_URL}/api/library/${encodeURIComponent(uid)}/file`;
}

function safeFileName(name: string): string {
    return name.replace(/[/:*?"<>|]/g, '_');
}

export async function downloadComic(uid: string, name: string): Promise<string | undefined> {
    if (isTauriPlatform()) {
        const saved = await invoke<boolean>('save_file', {
            url: withAuthQuery(streamUrl(uid)),
            name: safeFileName(name),
        });
        return saved ? 'the chosen folder' : undefined;
    }

    if (isAndroidPlatform()) {
        const path = `${ANDROID_FOLDER}/${safeFileName(name)}`;
        await Filesystem.downloadFile({
            url: streamUrl(uid),
            path,
            directory: Directory.Documents,
            headers: authHeaders(),
            recursive: true,
        });
        return `Documents/${path}`;
    }

    const link = document.createElement('a');
    link.href = withAuthQuery(streamUrl(uid));
    link.download = name;
    document.body.appendChild(link);
    link.click();
    link.remove();
    return undefined;
}
