import { toggleImmersiveMode } from '@/services/immersive.service';
import { isAndroidPlatform } from '@/services/server-config.service';

export function toggleFullscreen(): void {
    if (isAndroidPlatform()) toggleImmersiveMode();
    else if (document.fullscreenElement) void document.exitFullscreen();
    else void document.documentElement.requestFullscreen();
}
