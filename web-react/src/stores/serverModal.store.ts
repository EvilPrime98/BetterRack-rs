import { create } from 'zustand';
import {
    getStoredServerUrl,
    isRemoteModeEnabled,
    needsServerSetup,
    setServerUrl,
    setRemoteServer,
    setStoredApiKey,
    isAndroidPlatform,
    verifyServer,
} from '../services/server-config.service';

export { getStoredServerUrl };

let resolver: (() => void) | null = null;

interface IServerModalStore {
    isVisible: boolean;
    isMandatory: boolean;
    error: string;
    isChecking: boolean;
    /** Resolves immediately if no server setup is needed, otherwise opens the modal and waits for submit. */
    ensureServerConfigured: () => Promise<void>;
    openServerModal: () => void;
    closeServerModal: () => void;
    submitServer: (url: string, remote?: { enabled: boolean; apiKey: string }) => Promise<void>;
}

export const useServerModalStore = create<IServerModalStore>((set, get) => ({
    isVisible: false,
    isMandatory: false,
    error: '',
    isChecking: false,

    ensureServerConfigured: (): Promise<void> => {
        if (!needsServerSetup()) return Promise.resolve();
        set({ error: '', isMandatory: true, isVisible: true });
        return new Promise<void>((resolve) => {
            resolver = resolve;
        });
    },

    openServerModal: () => {
        set({ error: '', isMandatory: false, isVisible: true });
    },

    closeServerModal: () => {
        if (get().isMandatory) return;
        set({ isVisible: false });
    },

    submitServer: async (url, remote) => {
        if (get().isChecking) return;
        const trimmed = url.trim();
        if (!trimmed) {
            set({ error: 'Enter a server address.' });
            return;
        }
        const urlBefore = getStoredServerUrl();
        const remoteBefore = isRemoteModeEnabled();
        const apiKey = remote?.apiKey.trim() ?? '';
        set({ isChecking: true, error: '' });
        try {
            if (remote?.enabled || isAndroidPlatform()) {
                const problem = await verifyServer(trimmed, apiKey);
                if (problem) {
                    set({ error: problem });
                    return;
                }
            }
            if (remote?.enabled) await setRemoteServer(trimmed, apiKey);
            else {
                if (isAndroidPlatform()) await setStoredApiKey(apiKey);
                setServerUrl(trimmed);
            }
        } catch (e) {
            set({ error: String(e) });
            return;
        } finally {
            set({ isChecking: false });
        }
        set({ isVisible: false, isMandatory: false });
        resolver?.();
        resolver = null;
        if (getStoredServerUrl() !== urlBefore || isRemoteModeEnabled() !== remoteBefore) {
            window.location.reload();
        }
    },
}));
