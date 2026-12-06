import { useEffect, useState } from 'react';
import type { WikiComic } from 'better-wiki';
import styles from './comic-identifier.module.css';
import { BRButton } from '@/components/br-button/br-button';
import { commitIdentifyFrom, getComicInfo } from '@/services/library.service';
import { toast } from '@/services/toast.service';
import { useComicIdentStore } from '@/stores/comicIdent.store';

export function ComicInfoPreview({ uid }: { uid: string }) {
    const [loaded, setLoaded] = useState<{
        uid: string;
        comic: WikiComic | null;
        message: string;
    } | null>(null);

    useEffect(() => {
        let cancelled = false;
        getComicInfo(uid)
            .then((comic) => {
                if (!cancelled)
                    setLoaded({ uid, comic, message: 'This file has no ComicInfo.xml.' });
            })
            .catch((e: Error) => {
                if (!cancelled) setLoaded({ uid, comic: null, message: e.message });
            });
        return () => {
            cancelled = true;
        };
    }, [uid]);

    const current = loaded?.uid === uid ? loaded : null;
    const comic = current?.comic ?? null;

    const apply = () => {
        commitIdentifyFrom(uid, 'comicinfo')
            .then((stored) => {
                useComicIdentStore
                    .getState()
                    .setLastIdentified({ uid, comic: stored, metaSource: 'comicinfo' });
                toast.success('Comic identified');
            })
            .catch((e: Error) => toast.error(e.message));
        useComicIdentStore.getState().setIsVisible(false);
    };

    const rows = comic
        ? [
              ['Comic', comic.title],
              ['Volume', comic.volume],
              ['Issue', comic.issue],
              ['Year', comic.releaseDate?.releaseYear],
              ['Writer', comic.credits?.writers?.join(', ')],
              ['Artist', comic.credits?.artists?.join(', ')],
          ].filter(([, value]) => value)
        : [];

    return (
        <section className={styles.preview}>
            {comic ? (
                <dl className={styles.previewRows}>
                    {rows.map(([label, value]) => (
                        <div key={label}>
                            <dt>{label}</dt>
                            <dd>{value}</dd>
                        </div>
                    ))}
                </dl>
            ) : (
                <p className={styles.emptyState}>{current?.message ?? 'Reading the file…'}</p>
            )}

            <BRButton
                text="Apply"
                className={styles.applyButton}
                disabled={!comic}
                onClick={apply}
            />
        </section>
    );
}
