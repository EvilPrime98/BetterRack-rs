import { registerPlugin } from '@capacitor/core';
import { isAndroidPlatform } from '@/services/server-config.service';

interface ImmersivePlugin {
    setEnabled(options: { enabled: boolean }): Promise<void>;
}

const Immersive = registerPlugin<ImmersivePlugin>('Immersive');

const TAURI = (globalThis as { __BR_IMMERSIVE__?: { setEnabled(enabled: boolean): void } })
    .__BR_IMMERSIVE__;

let isImmersive = false;

export function hasImmersiveMode(): boolean {
    return isAndroidPlatform() || TAURI !== undefined;
}

export function setImmersiveMode(enabled: boolean): void {
    if (!hasImmersiveMode()) return;
    isImmersive = enabled;
    if (TAURI) TAURI.setEnabled(enabled);
    else Immersive.setEnabled({ enabled }).catch(() => {});
}

export function toggleImmersiveMode(): void {
    setImmersiveMode(!isImmersive);
}
