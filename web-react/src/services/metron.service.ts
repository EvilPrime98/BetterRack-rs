import type { WikiComic } from 'better-wiki';
import type { IMetronStatus } from '../settings.types';
import { API_URL, authHeaders } from './server-config.service';

async function request<T>(path: string, init: RequestInit = {}): Promise<T> {
    const response = await fetch(`${API_URL}/api/metron${path}`, {
        ...init,
        headers: { ...init.headers, ...authHeaders() },
    });
    const data = await response.json();
    if (!response.ok)
        throw new Error((data as { message?: string })?.message || 'Metron request failed.');
    return data as T;
}

export const getMetronStatus = () => request<IMetronStatus>('', { cache: 'no-store' });

export const saveMetronKey = (key: string) =>
    request<IMetronStatus>('/key', {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ key }),
    });

export const removeMetronKey = () => request<IMetronStatus>('/key', { method: 'DELETE' });

export const fetchMetronComics = (title: string) =>
    request<WikiComic[]>(`/comics?${new URLSearchParams({ title })}`);
