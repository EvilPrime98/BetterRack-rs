import { registerPlugin } from '@capacitor/core';
import { isAndroidPlatform } from '@/services/server-config.service';

interface ImmersivePlugin {
    setEnabled(options: { enabled: boolean }): Promise<void>;
}

const Immersive = registerPlugin<ImmersivePlugin>('Immersive');

let isImmersive = false;

export function setImmersiveMode(enabled: boolean): void {
    if (!isAndroidPlatform()) return;
    isImmersive = enabled;
    Immersive.setEnabled({ enabled }).catch(() => {});
}

export function toggleImmersiveMode(): void {
    setImmersiveMode(!isImmersive);
}
