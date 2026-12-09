import type { TOracleEvent, TOracleMessage } from '@/services/oracle.service';

export type ToolState = 'running' | 'pending_approval' | 'done' | 'error' | 'denied';

export type Item =
    | { kind: 'user'; text: string }
    | { kind: 'assistant'; text: string }
    | { kind: 'tool'; callId: string; name: string; args: unknown; state: ToolState; content?: string };

export function itemsFromMessages(messages: TOracleMessage[]): Item[] {
    const items: Item[] = [];
    const calls = new Map<string, Extract<Item, { kind: 'tool' }>>();
    for (const m of messages) {
        if (m.role === 'user') items.push({ kind: 'user', text: m.text });
        else if (m.role === 'assistant') {
            if (m.text) items.push({ kind: 'assistant', text: m.text });
            for (const c of m.calls) {
                const tool: Extract<Item, { kind: 'tool' }> = {
                    kind: 'tool',
                    callId: c.id,
                    name: c.name,
                    args: c.args,
                    state: 'running',
                };
                calls.set(c.id, tool);
                items.push(tool);
            }
        } else {
            for (const r of m.results) {
                const tool = calls.get(r.callId);
                if (tool) {
                    tool.state = r.state;
                    tool.content = r.content;
                }
            }
        }
    }
    return items;
}

export function applyEvent(items: Item[], event: TOracleEvent): Item[] {
    if (event.type === 'text') return [...items, { kind: 'assistant', text: event.text }];
    if (event.type === 'tool_call') {
        const next = items.filter((i) => !(i.kind === 'tool' && i.callId === event.callId));
        return [
            ...next,
            { kind: 'tool', callId: event.callId, name: event.name, args: event.args, state: event.state },
        ];
    }
    if (event.type === 'tool_result') {
        return items.map((i) =>
            i.kind === 'tool' && i.callId === event.callId
                ? { ...i, state: event.state, content: event.content }
                : i,
        );
    }
    return items;
}

export function parseSseBlock(block: string): TOracleEvent | undefined {
    const data = block
        .split('\n')
        .filter((l) => l.startsWith('data:'))
        .map((l) => l.slice(5).trimStart())
        .join('\n');
    if (!data) return undefined;
    try {
        return JSON.parse(data) as TOracleEvent;
    } catch {
        return undefined;
    }
}
