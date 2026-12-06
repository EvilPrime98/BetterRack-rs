import { hasImmersiveMode, toggleImmersiveMode } from '@/services/immersive.service';

export function toggleFullscreen(): void {
    if (hasImmersiveMode()) toggleImmersiveMode();
    else if (document.fullscreenElement) void document.exitFullscreen();
    else void document.documentElement.requestFullscreen();
}
