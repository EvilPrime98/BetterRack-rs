import type { AnchorHTMLAttributes, MouseEvent } from 'react';
import { Browser } from '@capacitor/browser';
import { invoke } from '@tauri-apps/api/core';
import { toast } from '@/services/toast.service';
import { isAndroidPlatform, isTauriPlatform } from '@/services/server-config.service';

export function ExternalLink({
    href,
    onClick,
    ...rest
}: AnchorHTMLAttributes<HTMLAnchorElement> & { href: string }) {
    function handleClick(e: MouseEvent<HTMLAnchorElement>) {
        onClick?.(e);
        if (e.defaultPrevented || !(isAndroidPlatform() || isTauriPlatform())) return;
        e.preventDefault();
        if (isTauriPlatform()) {
            invoke('open_url', { url: href }).catch((error) => toast.error(String(error)));
        } else {
            void Browser.open({ url: href });
        }
    }

    return (
        <a {...rest} href={href} target="_blank" rel="noopener noreferrer" onClick={handleClick} />
    );
}
