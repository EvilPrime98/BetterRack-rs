import { Capacitor } from '@capacitor/core';
import { invoke } from '@tauri-apps/api/core';

const STORAGE_KEY = 'br_server_url';
const REMOTE_MODE_KEY = 'br_remote_mode';
const API_KEY_STORAGE_KEY = 'br_server_api_key';

export function isAndroidPlatform(): boolean {
    return Capacitor.getPlatform() === 'android';
}

const LOCAL_SERVER = (globalThis as { __BR_LOCAL_SERVER__?: { url: string; apiKey: string } })
    .__BR_LOCAL_SERVER__;

export function isTauriPlatform(): boolean {
    return LOCAL_SERVER !== undefined;
}

export function isOnDeviceServer(): boolean {
    return isTauriPlatform() && !isRemoteModeEnabled();
}

export function isRemoteModeEnabled(): boolean {
    return localStorage.getItem(REMOTE_MODE_KEY) === '1';
}

export function getStoredServerUrl(): string {
    return localStorage.getItem(STORAGE_KEY) ?? '';
}

let vaultKey = '';

export function getStoredApiKey(): string {
    if (isOnDeviceServer()) return LOCAL_SERVER!.apiKey;
    if (isTauriPlatform()) return vaultKey;
    return localStorage.getItem(API_KEY_STORAGE_KEY) ?? '';
}

export async function initApiKey(): Promise<void> {
    if (!isTauriPlatform()) return;
    const plain = localStorage.getItem(API_KEY_STORAGE_KEY);
    if (plain) await setStoredApiKey(plain);
    else vaultKey = await invoke<string>('load_server_key');
}

export function needsServerSetup(): boolean {
    return (isAndroidPlatform() || isRemoteModeEnabled()) && !getStoredServerUrl();
}

function normalizeServerUrl(rawUrl: string): string {
    let url = rawUrl.trim();
    if (!/^https?:\/\//i.test(url)) url = `http://${url}`;
    return url.replace(/\/+$/, '');
}

export async function setStoredApiKey(apiKey: string): Promise<void> {
    if (isTauriPlatform()) {
        await invoke('save_server_key', { key: apiKey });
        vaultKey = apiKey;
        localStorage.removeItem(API_KEY_STORAGE_KEY);
    } else if (apiKey) localStorage.setItem(API_KEY_STORAGE_KEY, apiKey);
    else localStorage.removeItem(API_KEY_STORAGE_KEY);
}

export function setServerUrl(rawUrl: string): void {
    const normalized = normalizeServerUrl(rawUrl);
    localStorage.setItem(STORAGE_KEY, normalized);
    API_URL = normalized;
}

/** Opt-in path for non-Android clients: pairs a server URL with the remote-mode flag and an optional API key. */
export async function setRemoteServer(rawUrl: string, apiKey: string): Promise<void> {
    await setStoredApiKey(apiKey);
    setServerUrl(rawUrl);
    localStorage.setItem(REMOTE_MODE_KEY, '1');
}

export async function clearRemoteServer(): Promise<void> {
    await setStoredApiKey('');
    localStorage.removeItem(STORAGE_KEY);
    localStorage.removeItem(REMOTE_MODE_KEY);
}

const VERIFY_TIMEOUT_MS = 8000;

export async function verifyServer(rawUrl: string, apiKey: string): Promise<string> {
    try {
        const response = await fetch(`${normalizeServerUrl(rawUrl)}/api/settings`, {
            headers: apiKey ? { [API_KEY_HEADER]: apiKey } : {},
            signal: AbortSignal.timeout(VERIFY_TIMEOUT_MS),
        });
        if (response.status === 401 || response.status === 403) {
            return 'The server rejected the API key.';
        }
        const settings = await response.json().catch(() => null);
        return response.ok && Array.isArray(settings?.outputDirs)
            ? ''
            : 'That address is not a BetterRack server.';
    } catch {
        return 'Could not reach the server.';
    }
}

function resolveInitialApiUrl(): string {
    if (isAndroidPlatform() || isRemoteModeEnabled()) return getStoredServerUrl();
    return LOCAL_SERVER?.url ?? import.meta.env.VITE_API_URL ?? '';
}

export let API_URL = resolveInitialApiUrl();

const API_KEY_HEADER = 'x-br-api-key';
const API_KEY_QUERY_PARAM = 'key';

export function authHeaders(): Record<string, string> {
    const key = getStoredApiKey();
    return key ? { [API_KEY_HEADER]: key } : {};
}

/** Add the API key as a query parameter. Use this for URLs that cannot carry a custom header, such as <img src> and EventSource. */
export function withAuthQuery(url: string): string {
    const key = getStoredApiKey();
    if (!key) return url;
    const separator = url.includes('?') ? '&' : '?';
    return `${url}${separator}${API_KEY_QUERY_PARAM}=${encodeURIComponent(key)}`;
}
