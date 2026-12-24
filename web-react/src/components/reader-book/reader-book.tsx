import { useState } from 'react';
import type { CSSProperties } from 'react';
import { bookLayout } from '@/lib/spread';
import type { TSpread } from '@/lib/spread';
import { pageSrc } from '@/utils/reader.page.utils';
import styles from './reader-book.module.css';

type TSide = 'left' | 'right';

/** The comic as an open printed issue. Moving to a neighbouring spread swings a leaf across. */
export function ReaderBook({
    uid,
    spread,
    ratio,
    fitWidth,
}: {
    uid: string;
    spread: TSpread;
    ratio: (page: number) => number;
    fitWidth: boolean;
}) {
    const [shown, setShown] = useState<{ spread: TSpread; from: TSpread | null }>({
        spread,
        from: null,
    });
    if (shown.spread[0] !== spread[0] || shown.spread[1] !== spread[1]) {
        const adjacent = spread[0] === shown.spread[1] + 1 || spread[1] === shown.spread[0] - 1;
        setShown({ spread, from: adjacent ? shown.spread : null });
    }
    const from = shown.from;
    const forward = from !== null && shown.spread[0] > from[0];

    const toBook = bookLayout(shown.spread, ratio);
    const fromBook = from ? bookLayout(from, ratio) : toBook;

    const height = (span: number) => {
        const fitted = fitWidth ? `100vw / ${span}` : `min(100vw / ${span}, 100dvh)`;
        return `calc(var(--reader-zoom, 1) * ${fitted})`;
    };
    const widths = (book: typeof toBook) => {
        const h = height(book.span);
        const l = `calc(${h} * ${book.left?.w ?? 0})`;
        const r = `calc(${h} * ${book.right?.w ?? 0})`;
        return { l, r, half: `max(${l}, ${r})`, shift: `calc((${l} - ${r}) / 2)` };
    };
    const to = widths(toBook);
    const old = widths(fromBook);

    const turningHalf = `max(${to.half}, ${old.half})`;
    const width = from ? `calc(${turningHalf} * 2)` : `calc(${to.l} + ${to.r})`;
    const spine = (shift: string) => (from ? `calc(${turningHalf} + ${shift})` : to.l);

    const leaf = (book: typeof toBook, side: TSide, motion?: string) => {
        const data = book[side];
        if (!data) return null;
        const h = height(book.span);
        const open = book.left && book.right;
        return (
            <div
                key={`${data.page}-${side}`}
                className={[styles.leaf, styles[side], open ? styles.open : '', motion ?? '']
                    .filter(Boolean)
                    .join(' ')}
                style={{ width: `calc(${h} * ${data.w})`, height: h }}
                onAnimationEnd={
                    motion === styles.landing
                        ? () => setShown({ spread: shown.spread, from: null })
                        : undefined
                }
            >
                <img
                    src={pageSrc(uid, data.page)}
                    alt={`${uid} — page ${data.page}`}
                    draggable={false}
                    style={{
                        width: data.half ? '200%' : '100%',
                        left: data.half && side === 'right' ? '-100%' : 0,
                    }}
                />
            </div>
        );
    };

    const lifted: TSide = forward ? 'right' : 'left';
    const landing: TSide = forward ? 'left' : 'right';

    return (
        <div
            // A new element per spread restarts the animations.
            key={shown.spread[0]}
            className={styles.book}
            style={{
                width,
                height: from
                    ? `max(${height(toBook.span)}, ${height(fromBook.span)})`
                    : height(toBook.span),
            }}
        >
            <div
                className={from ? `${styles.spine} ${styles.moving}` : styles.spine}
                style={
                    {
                        left: spine(to.shift),
                        '--spine-from': spine(old.shift),
                    } as CSSProperties
                }
            >
                {from ? (
                    <>
                        {leaf(toBook, lifted)}
                        {leaf(fromBook, landing)}
                        {leaf(fromBook, lifted, styles.lifting)}
                        {leaf(toBook, landing, styles.landing)}
                    </>
                ) : (
                    <>
                        {leaf(toBook, 'left')}
                        {leaf(toBook, 'right')}
                    </>
                )}
            </div>
        </div>
    );
}
