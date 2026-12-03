import styles from './comic-card.module.css';
import { isDevicePath } from '@/lib/device-folder';
import { MarkAsReadButton } from './mark-as-read-button';
import { DeleteFileButton } from './delete-button';
import { MoveFileButton } from './move-button';
import { RefreshComicButton } from './refresh-comic-button';
import { DownloadComicButton } from './download-button';

export function ComicCardActions({
    uid,
    name,
    path,
    onComicRefreshed,
}: {
    uid: string;
    name: string;
    path: string;
    onComicRefreshed: () => void;
}) {
    const canManage = !isDevicePath(path);

    return (
        <div className={styles.actions}>
            <MarkAsReadButton uid={uid} />
            <DownloadComicButton uid={uid} name={name} />
            {canManage && <MoveFileButton uid={uid} name={name} />}
            <RefreshComicButton uid={uid} onRefreshed={onComicRefreshed} />
            {canManage && <DeleteFileButton uid={uid} />}
        </div>
    );
}
