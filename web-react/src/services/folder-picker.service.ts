import { invoke } from '@tauri-apps/api/core';

export function pickLibraryFolder(): Promise<string | null> {
    return invoke('pick_folder');
}
