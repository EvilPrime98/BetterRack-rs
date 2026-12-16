import { create } from 'zustand';
import type { IComicLSCache } from '../library.types';
import { getComicData, updateComicData } from '../services/comic-data.service';

const PERSIST_DEBOUNCE_MS = 400;
const persistTimers = new Map<string, ReturnType<typeof setTimeout>>();
let initPromise: Promise<void> | null = null;

// uid → the last save sent for it. Each waits for the one before, so an older save can't land last.
const inFlight = new Map<string, Promise<unknown>>();

function persist(uid: string, data: IComicLSCache): void {
    const previous = inFlight.get(uid) ?? Promise.resolve();
    inFlight.set(uid, previous.then(() => updateComicData(uid, data)).catch(console.error));
}

interface IComicCacheStore {
    cache: Record<string, IComicLSCache>;
    init: () => Promise<void>;
    ready: () => Promise<void>;
    getCacheById: (uid: string) => IComicLSCache | undefined;
    setCacheById: (uid: string, pref: Partial<IComicLSCache>) => void;
    flushPending: () => Promise<void>;
    subscribeById: (uid: string, fn: (entry: IComicLSCache | undefined) => void) => () => void;
}

export const useComicCacheStore = create<IComicCacheStore>((set, get, api) => ({
    cache: {},

    init: () => {
        initPromise = (async () => {
            const data = await getComicData();
            set({ cache: data });
        })();
        return initPromise;
    },

    ready: () => initPromise ?? Promise.resolve(),

    getCacheById: (uid) => get().cache[uid],

    setCacheById: (uid, pref) => {
        const currCache = { ...get().cache };
        currCache[uid] = { ...currCache[uid], ...pref };
        set({ cache: currCache });

        const existingTimer = persistTimers.get(uid);
        if (existingTimer) clearTimeout(existingTimer);
        persistTimers.set(
            uid,
            setTimeout(() => {
                persistTimers.delete(uid);
                persist(uid, currCache[uid]);
            }, PERSIST_DEBOUNCE_MS),
        );
    },

    flushPending: async () => {
        for (const [uid, timer] of persistTimers) {
            clearTimeout(timer);
            persist(uid, get().cache[uid]);
        }
        persistTimers.clear();
        await Promise.all(inFlight.values());
    },

    subscribeById: (uid, fn) => {
        let lastEntry = get().cache[uid];
        return api.subscribe((state) => {
            const entry = state.cache[uid];
            if (entry === lastEntry) return;
            lastEntry = entry;
            fn(entry);
        });
    },
}));
