import { useState } from 'react';
import { useDownloadDirModalContext } from '@/context/DownloadDirModalContext.hooks';
import { useLinkPickerModalContext } from '@/context/LinkPickerModalContext.hooks';
import { getComicLinks, startDownloadJob } from '@/services/store.service';
import { DOWNLOAD_TRACKER } from '@/services/download-guard.service';
import { toast } from '@/services/toast.service';
import { STRAT, type IStoreLink, type IStorePost, type TCardState } from '@/store.types';

export function useStoreDownload(item: IStorePost) {
    const { openDownloadDirModal } = useDownloadDirModalContext();
    const { openLinkPickerModal } = useLinkPickerModalContext();
    const [state, setState] = useState<TCardState>({ status: 'idle' });

    async function startDownload(link: IStoreLink) {
        if (!item.id) return;

        const outputDir = await openDownloadDirModal(link.title);

        if (!outputDir) {
            setState({ status: 'idle' });
            return;
        }

        try {
            await startDownloadJob({
                id: item.id,
                title: link.title,
                uuid: link.uuid,
                outputDir,
                strat: STRAT,
            });
            DOWNLOAD_TRACKER.started();
            setState({ status: 'idle' });
            toast.success('Download in progress');
        } catch (e) {
            const message = e instanceof Error ? e.message : 'Download failed.';
            setState({ status: 'error', message });
            toast.error(message);
        }
    }

    async function download() {
        if (!item.id) return;

        setState({ status: 'links-loading' });

        try {
            const links = await getComicLinks(item.id, STRAT);
            if (links.length === 0) {
                setState({ status: 'error', message: 'No download links found.' });
                return;
            }
            if (links.length === 1) {
                await startDownload(links[0]);
                return;
            }

            const chosen = await openLinkPickerModal(links, item.title);

            if (!chosen) {
                setState({ status: 'idle' });
                return;
            }

            await startDownload(chosen);
        } catch (e) {
            const message = e instanceof Error ? e.message : 'Failed to fetch links.';
            setState({ status: 'error', message });
            toast.error(message);
        }
    }

    return { state, download };
}
