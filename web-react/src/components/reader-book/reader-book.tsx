import { useState } from 'react';
import type { CSSProperties } from 'react';
import { bookLayout } from '@/lib/spread';
import type { TSpread } from '@/lib/spread';
import { pageSrc } from '@/utils/reader.page.utils';
import styles from './reader-book.module.css';

type TSide = 'left' | 'right';

/** Room kept around the book for its page edges and shadow, in px. */
const MARGIN_X = 20;
const MARGIN_Y = 14;

/** The comic as an open printed issue. Moving to a neighbouring spread swings a leaf across. */
export function ReaderBook({
    uid,
    spread,
    total,
    ratio,
    fitWidth,
}: {
    uid: string;
    spread: TSpread;
    total: number;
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

    const toBook = bookLayout(shown.spread, total, ratio);
    const fromBook = from ? bookLayout(from, total, ratio) : toBook;

    const height = (span: number) => {
        const across = `(100vw - ${MARGIN_X * 2}px) / ${span}`;
        const fitted = fitWidth ? across : `min(${across}, 100dvh - ${MARGIN_Y * 2}px)`;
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
    const width = from ? `${turningHalf} * 2` : `${to.l} + ${to.r}`;
    const tallest = from
        ? `max(${height(toBook.span)}, ${height(fromBook.span)})`
        : height(toBook.span);
    const spine = (shift: string) =>
        `calc(${MARGIN_X}px + ${from ? `${turningHalf} + ${shift}` : to.l})`;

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

    const backing = (book: typeof toBook, side: TSide) => {
        const data = book[side];
        if (!data) return null;
        const h = height(book.span);
        return (
            <div
                key={`backing-${side}`}
                className={`${styles.backing} ${styles[side]}`}
                style={
                    {
                        width: `calc(${h} * ${data.w} + ${data.stack}px)`,
                        height: h,
                        '--stack': `${data.stack}px`,
                    } as CSSProperties
                }
            />
        );
    };

    const castShadow = (book: typeof toBook, turning: typeof toBook, side: TSide) => {
        const data = book[side];
        if (!data) return null;
        const h = height(book.span);
        return (
            <div
                key={`cast-${side}`}
                className={[styles.cast, styles[side], turning === toBook ? styles.castLanding : '']
                    .filter(Boolean)
                    .join(' ')}
                style={
                    {
                        width: `calc(${h} * ${data.w})`,
                        height: h,
                        '--reach': `calc(${height(turning.span)} * ${turning[side]?.w ?? 0})`,
                    } as CSSProperties
                }
            />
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
                width: `calc(${width} + ${MARGIN_X * 2}px)`,
                height: `calc(${tallest} + ${MARGIN_Y * 2}px)`,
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
                        {backing(toBook, lifted)}
                        {backing(fromBook, landing)}
                        {leaf(toBook, lifted)}
                        {leaf(fromBook, landing)}
                        {castShadow(toBook, fromBook, lifted)}
                        {castShadow(fromBook, toBook, landing)}
                        {leaf(fromBook, lifted, styles.lifting)}
                        {leaf(toBook, landing, styles.landing)}
                    </>
                ) : (
                    <>
                        {backing(toBook, 'left')}
                        {backing(toBook, 'right')}
                        {leaf(toBook, 'left')}
                        {leaf(toBook, 'right')}
                    </>
                )}
            </div>
        </div>
    );
}
