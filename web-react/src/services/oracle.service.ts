import { API_URL } from './library.service';
import { authHeaders } from './server-config.service';
import { parseSseBlock } from '@/lib/oracle-items';

const ADMIN_KEY_STORAGE = 'br_oracle_admin_key';

export interface IOracleStatus {
    configured: boolean;
    provider: '' | 'openai' | 'anthropic' | 'claude-cli';
    baseUrl: string;
    model: string;
    systemPrompt: string;
    readOnly: boolean;
    hasKey: boolean;
    admin: boolean;
}

export interface IOracleConfigUpdate {
    provider?: IOracleStatus['provider'];
    baseUrl?: string;
    model?: string;
    apiKey?: string;
    clearApiKey?: boolean;
    systemPrompt?: string;
    readOnly?: boolean;
}

export interface IOracleCall {
    id: string;
    name: string;
    args: unknown;
}

export interface IOracleToolResult {
    callId: string;
    name: string;
    content: string;
    state: 'done' | 'error' | 'denied';
}

export type TOracleMessage =
    | { role: 'user'; text: string }
    | { role: 'assistant'; text: string; calls: IOracleCall[] }
    | { role: 'tool'; results: IOracleToolResult[] };

export interface IOracleSummary {
    id: string;
    title: string;
    updatedAt: number;
}

export interface IOracleConversation extends IOracleSummary {
    createdAt: number;
    messages: TOracleMessage[];
}

export interface IOracleApproval {
    callId: string;
    conversationId: string;
    name: string;
    args: unknown;
}

export type TOracleEvent =
    | { type: 'text'; text: string }
    | {
          type: 'tool_call';
          callId: string;
          name: string;
          args: unknown;
          tier: 'read' | 'write' | 'destructive';
          state: 'running' | 'pending_approval';
      }
    | { type: 'tool_result'; callId: string; name: string; content: string; state: IOracleToolResult['state'] }
    | { type: 'done' }
    | { type: 'error'; message: string };

export function getAdminKey(): string {
    return localStorage.getItem(ADMIN_KEY_STORAGE) ?? '';
}

export function setAdminKey(key: string): void {
    if (key) localStorage.setItem(ADMIN_KEY_STORAGE, key);
    else localStorage.removeItem(ADMIN_KEY_STORAGE);
}

function headers(json = false): Record<string, string> {
    const h: Record<string, string> = { ...authHeaders() };
    const admin = getAdminKey();
    if (admin) h['x-br-admin-key'] = admin;
    if (json) h['Content-Type'] = 'application/json';
    return h;
}

async function request<T>(method: string, path: string, body?: unknown): Promise<T> {
    const response = await fetch(`${API_URL}/api/oracle${path}`, {
        method,
        headers: headers(body !== undefined),
        body: body === undefined ? undefined : JSON.stringify(body),
    });
    const data = await response.json().catch(() => ({}));
    if (!response.ok) throw new Error(data.message || 'Request failed');
    return data as T;
}

export const oracleStatus = () => request<IOracleStatus>('GET', '/status');
export const saveOracleConfig = (update: IOracleConfigUpdate) =>
    request<IOracleStatus>('PUT', '/config', update);
export const listConversations = () => request<IOracleSummary[]>('GET', '/conversations');
export const createConversation = () => request<IOracleConversation>('POST', '/conversations');
export const getConversation = (id: string) =>
    request<IOracleConversation>('GET', `/conversations/${id}`);
export const deleteConversation = (id: string) =>
    request<unknown>('DELETE', `/conversations/${id}`);
export const listApprovals = () => request<IOracleApproval[]>('GET', '/approvals');
export const answerApproval = (callId: string, approve: boolean) =>
    request<unknown>('POST', `/approvals/${encodeURIComponent(callId)}`, { approve });

/** Send a message and hand every streamed event to `onEvent`. Resolves when the stream ends. */
export async function sendMessage(
    id: string,
    text: string,
    onEvent: (event: TOracleEvent) => void,
    signal?: AbortSignal,
): Promise<void> {
    const response = await fetch(`${API_URL}/api/oracle/conversations/${id}/messages`, {
        method: 'POST',
        headers: headers(true),
        body: JSON.stringify({ text }),
        signal,
    });
    if (!response.ok || !response.body) {
        const data = await response.json().catch(() => ({}));
        throw new Error(data.message || 'Request failed');
    }
    const reader = response.body.getReader();
    const decoder = new TextDecoder();
    let buffer = '';
    for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        buffer += decoder.decode(value, { stream: true }).replace(/\r\n/g, '\n');
        let cut: number;
        while ((cut = buffer.indexOf('\n\n')) !== -1) {
            const event = parseSseBlock(buffer.slice(0, cut));
            buffer = buffer.slice(cut + 2);
            if (event) onEvent(event);
        }
    }
}
