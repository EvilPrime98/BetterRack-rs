import { Link } from 'react-router-dom';
import styles from './folder-card.module.css';
import { ChevronDownIcon } from '@/icons/chevron.icon';
import { useComicsTypeStore } from '@/stores/comicsTypes.store';
//import { FolderCardStack } from "./folder-card-stack";
import { FolderCardBasic } from './folder-card-basic';
import { FolderCardActions } from './folder-card-actions';
import { dragSourceProps, dropTargetProps } from '@/lib/drag-move';

export function FolderCard({
    title,
    uid,
    dragMove = false,
}: {
    title: string;
    uid: string;
    dragMove?: boolean;
}) {
    const comicsType = useComicsTypeStore((s) => s.type);

    return (
        <article
            {...dragSourceProps(uid, dragMove)}
            {...dropTargetProps(uid, dragMove)}
            className={[
                styles.folderCard,
                ...(comicsType === 'detail' ? [styles.detailMode] : []),
            ].join(' ')}
        >
            <Link to={`/${uid}`} className={styles.cardLink}>
                {/* {   (stackCovers.length)
                    ? <FolderCardStack
                        title={title}
                        stackCovers={stackCovers} 
                    />
                    : <FolderCardBasic 
                        title={title} 
                    />
                } */}

                <FolderCardBasic title={title} />

                <div className={styles.body}>
                    <span className={styles.kind}>Folder</span>
                    <p className={styles.title}>{title}</p>
                </div>

                <span className={styles.chevron} aria-hidden="true">
                    <ChevronDownIcon size={14} color="currentColor" />
                </span>

                <FolderCardActions title={title} uid={uid} />
            </Link>
        </article>
    );
}
