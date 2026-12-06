import { useEffect, useRef, useState } from 'react';
import type { WikiComic } from 'better-wiki';
import type { IComicFilters, ILibraryResponseItem } from '@/library.types';
import { useComicIdentStore } from '@/stores/comicIdent.store';
import { identifyLibraryEntry } from '@/services/library.service';
import { toast } from '@/services/toast.service';

const QUEUED_RETRY_MS = 5000;
const SLOW_RETRY_MS = 30000;

let toldPaused = false;

function tellPaused(paused: boolean) {
    if (paused && !toldPaused)
        toast.error('Metron identification is paused. Check your API key in Settings.');
    toldPaused = paused;
}

interface IPoll {
    again: boolean;
    paused: boolean;
}

const stopPoll = (poll: IPoll | null): IPoll | null => poll && { ...poll, again: false };

export function useComicIdentification(
    item: ILibraryResponseItem,
    filters: IComicFilters | undefined,
) {
    const [comic, setComic] = useState<WikiComic | null>(item.comic ?? null);
    const [metaSource, setMetaSource] = useState(item.metaSource);
    const [identified, setIdentified] = useState(item.identified !== false);
    const [isLoadingInfo, setIsLoadingInfo] = useState(item.identified === undefined);
    const [poll, setPoll] = useState<IPoll | null>(null);
    const articleRef = useRef<HTMLElement>(null);

    const lastIdentified = useComicIdentStore((s) => s.lastIdentified);
    const lastUnidentified = useComicIdentStore((s) => s.lastUnidentified);
    const lastQueued = useComicIdentStore((s) => s.lastQueued);

    const [prevLastIdentified, setPrevLastIdentified] = useState(lastIdentified);
    if (lastIdentified !== prevLastIdentified) {
        setPrevLastIdentified(lastIdentified);
        if (lastIdentified?.uid === item.uid) {
            setComic(lastIdentified.comic);
            setMetaSource(lastIdentified.metaSource);
            setIdentified(true);
            setIsLoadingInfo(false);
            setPoll(stopPoll);
        }
    }

    const [prevLastUnidentified, setPrevLastUnidentified] = useState(lastUnidentified);
    if (lastUnidentified !== prevLastUnidentified) {
        setPrevLastUnidentified(lastUnidentified);
        if (lastUnidentified?.uid === item.uid) {
            setComic(null);
            setMetaSource(undefined);
            setIdentified(false);
            setIsLoadingInfo(false);
            setPoll(stopPoll);
        }
    }

    const [prevLastQueued, setPrevLastQueued] = useState(lastQueued);
    if (lastQueued !== prevLastQueued) {
        setPrevLastQueued(lastQueued);
        if (lastQueued?.uid === item.uid) {
            setComic(null);
            setMetaSource(undefined);
            setIsLoadingInfo(!lastQueued.paused);
            setPoll({ again: true, paused: lastQueued.paused });
        }
    }

    const filtering = filters !== undefined && Object.keys(filters).length > 0;

    useEffect(() => {
        if (poll ? !poll.again : item.identified !== undefined) return undefined;

        let cancelled = false;
        let timer: ReturnType<typeof setTimeout> | undefined;

        const lookUp = () => {
            if (!poll) setIsLoadingInfo(true);
            identifyLibraryEntry(item.uid)
                .then((resolved) => {
                    if (cancelled) return;
                    const paused = resolved.paused === true;
                    tellPaused(paused);
                    if (resolved.queued || paused) {
                        setIsLoadingInfo(!paused);
                        setPoll({ again: true, paused });
                        return;
                    }
                    setComic(resolved.comic ?? null);
                    setMetaSource(resolved.metaSource);
                    setIdentified(resolved.identified === true);
                    setIsLoadingInfo(false);
                    setPoll(stopPoll);
                })
                .catch(() => {
                    if (cancelled) return;
                    setIsLoadingInfo(false);
                    setPoll(stopPoll);
                });
        };

        let due = !poll;
        let visible = filtering;
        const lookUpWhenReady = () => {
            if (!due || !visible) return;
            observer.disconnect();
            lookUp();
        };

        const observer = new IntersectionObserver(
            (entries) => {
                visible = entries.some((e) => e.isIntersecting);
                lookUpWhenReady();
            },
            { rootMargin: '200px' },
        );
        if (!filtering && articleRef.current) observer.observe(articleRef.current);

        if (poll) {
            const delay = poll.paused || filtering ? SLOW_RETRY_MS : QUEUED_RETRY_MS;
            timer = setTimeout(() => {
                due = true;
                lookUpWhenReady();
            }, delay);
        } else {
            lookUpWhenReady();
        }

        return () => {
            cancelled = true;
            clearTimeout(timer);
            observer.disconnect();
        };
    }, [item.uid, item.identified, filtering, poll]);

    return {
        comic,
        metaSource,
        identified,
        isLoadingInfo,
        articleRef,
    };
}
