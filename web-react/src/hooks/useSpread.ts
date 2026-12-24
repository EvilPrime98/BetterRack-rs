import { useEffect, useState } from 'react';
import { spreadAt } from '@/lib/spread';
import { pageSrc } from '@/utils/reader.page.utils';

/** How far back pages are measured, and how many of them load at once. */
const MEASURE_RADIUS = 64;
const MEASURE_BATCH = 4;
/** Page width / height used until the real image has been seen. */
const DEFAULT_RATIO = 2 / 3;

/**
 * The pages facing each other at `page`, with the ratio of every page seen so far. Which pages
 * pair up depends on the wide ones before them, so those are measured too.
 */
export function useSpread(uid: string | undefined, total: number, page: number, enabled: boolean) {
    const [ratios, setRatios] = useState<ReadonlyMap<number, number>>(() => new Map());
    const [requested] = useState(() => new Set<string>());

    const ratio = (p: number) => ratios.get(p) ?? DEFAULT_RATIO;
    const spread = spreadAt(page, total, (p) => ratio(p) > 1);
    const [first, last] = spread;

    useEffect(() => {
        if (!enabled || !uid || total === 0) return;
        const load = (p: number) => {
            if (requested.has(`${uid}/${p}`)) return;
            requested.add(`${uid}/${p}`);
            const image = new Image();
            image.onload = () => {
                if (image.naturalHeight === 0) return;
                setRatios((seen) => new Map(seen).set(p, image.naturalWidth / image.naturalHeight));
            };
            image.src = pageSrc(uid, p);
        };
        // Both neighbouring spreads, which a turn uncovers.
        for (let p = Math.max(1, first - 2); p <= Math.min(total, last + 2); ++p) load(p);
        let loading = 0;
        for (let p = first - 1; p >= Math.max(1, first - MEASURE_RADIUS); --p) {
            const known = ratios.get(p);
            if ((known !== undefined && known > 1) || loading >= MEASURE_BATCH) break;
            if (known === undefined) {
                load(p);
                ++loading;
            }
        }
    }, [enabled, uid, total, first, last, ratios, requested]);

    return { spread, ratio };
}
