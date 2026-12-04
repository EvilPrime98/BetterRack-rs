import type { ReactNode } from 'react';
import type { ReleaseDate, WikiComic } from 'better-wiki';
import styles from './comic-card.module.css';
import type { TMetaSource } from '@/library.types';
import { Link } from 'react-router-dom';
import { InfoRow } from './info-row';
import { writerHref } from '@/lib/writer-filter';
import { Loader } from '@/components/loader/loader';
import { FandomIcon } from '@/icons/fandom.icon';
import { XmlIcon } from '@/icons/xml.icon';
import { MetronIcon } from '@/icons/metron.icon';
import { ExternalLink } from '@/components/external-link/external-link';
//import { CrButton } from '../cr-button/cr-button';

const metaSourceLabel: Record<TMetaSource, string> = {
    wiki: 'From wiki',
    comicinfo: 'From ComicInfo.xml',
    metron: 'From Metron',
};

const metaSourceIcon: Record<TMetaSource, ReactNode> = {
    wiki: <FandomIcon size={11} />,
    comicinfo: <XmlIcon size={15} color="#334155" />,
    metron: <MetronIcon size={13} color="#334155" />,
};

type TAttributed = { attribution?: { source: string; url: string }[] };

function formatReleaseDate(releaseDate?: ReleaseDate | null): string {
    const { releaseMonth, releaseDay, releaseYear } = releaseDate || {};
    if (!releaseMonth || !releaseDay || !releaseYear) return '';
    return [releaseMonth, releaseDay].map((n) => n.padStart(2, '0')).join('/') + `/${releaseYear}`;
}

export function ComicCardInfo({
    comic,
    metaSource,
    isLoading,
}: {
    comic: WikiComic | null;
    metaSource?: TMetaSource;
    isLoading?: boolean;
}) {
    if (isLoading) {
        return (
            <div className={styles.info}>
                <Loader visible size={16} className={styles.infoLoader} />
            </div>
        );
    }

    if (!comic) {
        return (
            <div className={styles.info}>
                <p className={styles.infoEmpty}>No information found.</p>
            </div>
        );
    }

    const released = formatReleaseDate(comic?.releaseDate);

    const writers = comic?.credits?.writers || [];
    const attribution = (comic as WikiComic & TAttributed).attribution ?? [];

    //const viewMoreURL = `/details/${comic?.pageId}?sourceWiki=${comic?.sourceWiki}`;

    return (
        <div className={styles.info}>
            {metaSource && (
                <div
                    className={styles.metaSourceBadge}
                    role="img"
                    aria-label={metaSourceLabel[metaSource]}
                    title={metaSourceLabel[metaSource]}
                >
                    {metaSourceIcon[metaSource]}
                </div>
            )}

            <InfoRow label="Comic" value={comic?.title || ''} />

            <InfoRow label="Volume" value={comic?.volume || ''} />

            <InfoRow label="Issue" value={comic?.issue || ''} />

            <InfoRow label="Year" value={comic?.releaseDate?.releaseYear || ''} />

            <InfoRow label="Writer" value={writers.join(', ')}>
                {writers.map((writer, i) => (
                    <span key={writer}>
                        {i > 0 && ', '}
                        <Link to={writerHref(writer)} onClick={(e) => e.stopPropagation()}>
                            {writer}
                        </Link>
                    </span>
                ))}
            </InfoRow>

            <InfoRow label="Artist" value={(comic?.credits?.artists || []).join(', ')} />

            <InfoRow label="Released" value={released} />

            <InfoRow label="Credit" value={attribution.map((a) => a.source).join(', ')}>
                {attribution.map((a, i) => (
                    <span key={a.url}>
                        {i > 0 && ', '}
                        <ExternalLink href={a.url} onClick={(e) => e.stopPropagation()}>
                            {a.source}
                        </ExternalLink>
                    </span>
                ))}
            </InfoRow>

            {/* <CrButton
                text="View More"
                className={styles.viewMore}
                onClick={() => navigate(viewMoreURL)}
            /> */}
        </div>
    );
}
