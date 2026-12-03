import { App } from '@capacitor/app';
import { isAndroidPlatform } from '@/services/server-config.service';

export function registerBackButton(): void {
    if (!isAndroidPlatform()) return;
    void App.addListener('backButton', ({ canGoBack }) => {
        if (canGoBack) window.history.back();
        else void App.exitApp();
    });
}
