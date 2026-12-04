import type { WikiComic } from 'better-wiki';
import styles from './comic-identifier.module.css';
import { ImageGen } from '../image-generic/image-generic';
import { useComicIdentStore } from '@/stores/comicIdent.store';
import { commitIdentifyFile, commitIdentifyFrom } from '../../services/library.service';
import { toast } from '@/services/toast.service';

export function SuggestionCard({ comic, source }: { comic: WikiComic; source: 'wiki' | 'metron' }) {
    const meta = [comic.volume, comic.issue ? `#${comic.issue}` : null].filter(Boolean).join(' · ');

    const onClick = () => {
        const uid = useComicIdentStore.getState().itemUid;
        if (source === 'metron') {
            commitIdentifyFrom(uid, 'metron', comic.pageId)
                .then((stored) => {
                    useComicIdentStore
                        .getState()
                        .setLastIdentified({ uid, comic: stored, metaSource: 'metron' });
                    toast.success('Comic identified');
                })
                .catch((e: Error) => toast.error(e.message));
        } else {
            commitIdentifyFile(uid, comic).catch(console.error);
            useComicIdentStore.getState().setLastIdentified({ uid, comic, metaSource: 'wiki' });
        }
        useComicIdentStore.getState().setIsVisible(false);
    };

    return (
        <button type="button" className={styles.suggestionCard} onClick={onClick}>
            <div className={styles.suggestionCover}>
                <ImageGen src={comic.cover} />
            </div>

            <div className={styles.suggestionInfo}>
                <p className={styles.suggestionTitle}>{comic.title}</p>
                <p className={styles.suggestionMeta}>{meta}</p>
            </div>
        </button>
    );
}
