import { useNavigate } from 'react-router-dom';
import { ItemsGrid } from '@/components/items-grid/items-grid';
import { Layout } from '@/layout';
import { useComicsTypeStore } from '@/stores/comicsTypes.store';
import { useReading } from '@/hooks/useReading';
import { ArrowLeftIcon } from '@/icons/arrow-left.icon';
import { LayoutSelector } from '@/components/layout/layout-selector';
import styles from './reading-page.module.css';
import { EmptyNote, FilteredOutNote } from '@/components/empty-note/empty-note';
import { useFilteredOut } from '@/hooks/useFilteredOut';

export function ReadingPage() {
    const navigate = useNavigate();
    const { items, isLoading, error, retry } = useReading();
    const filteredOut = useFilteredOut(items);
    const comicsType = useComicsTypeStore((s) => s.type);

    return (
        <Layout>
            <section className={styles.page}>
                <header className={styles.header}>
                    <div className={styles.left}>
                        <button
                            type="button"
                            className={styles.backButton}
                            onClick={() => navigate('/')}
                            aria-label="Back to library"
                        >
                            <ArrowLeftIcon size={16} />
                        </button>

                        <div className={styles.summary}>
                            <span className={styles.eyebrow}>Keep reading</span>
                            <h1 className={styles.title}>Currently reading</h1>
                        </div>
                    </div>

                    <div className={styles.right}>
                        <LayoutSelector />
                    </div>
                </header>

                {isLoading ? (
                    <p className={styles.empty}>Loading comics in progress…</p>
                ) : error ? (
                    <EmptyNote className={styles.empty} action={{ label: 'Retry', run: retry }}>
                        {error}
                    </EmptyNote>
                ) : items.length === 0 ? (
                    <p className={styles.empty}>Nothing in progress.</p>
                ) : filteredOut ? (
                    <FilteredOutNote className={styles.empty} />
                ) : (
                    <section
                        className={[
                            styles.comicContainer,
                            comicsType === 'detail' ? styles.detailLayout : '',
                        ]
                            .filter(Boolean)
                            .join(' ')}
                    >
                        <ItemsGrid items={items} />
                    </section>
                )}
            </section>
        </Layout>
    );
}
