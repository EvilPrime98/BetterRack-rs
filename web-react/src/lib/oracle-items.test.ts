import { describe, expect, it } from 'vitest';
import { applyEvent, itemsFromMessages, parseSseBlock } from './oracle-items';

describe('oracle items', () => {
    it('joins a tool result onto its call', () => {
        const items = itemsFromMessages([
            { role: 'user', text: 'hi' },
            { role: 'assistant', text: '', calls: [{ id: 'c1', name: 'library_list', args: {} }] },
            { role: 'tool', results: [{ callId: 'c1', name: 'library_list', content: '[]', state: 'done' }] },
            { role: 'assistant', text: 'empty', calls: [] },
        ]);
        expect(items.map((i) => i.kind)).toEqual(['user', 'tool', 'assistant']);
        expect(items[1]).toMatchObject({ state: 'done', content: '[]' });
    });

    it('tracks a call from approval to result', () => {
        let items = applyEvent([], {
            type: 'tool_call', callId: 'c1', name: 'file_delete', args: {}, tier: 'destructive', state: 'pending_approval',
        });
        items = applyEvent(items, {
            type: 'tool_call', callId: 'c1', name: 'file_delete', args: {}, tier: 'destructive', state: 'running',
        });
        items = applyEvent(items, { type: 'tool_result', callId: 'c1', name: 'file_delete', content: 'x', state: 'denied' });
        expect(items).toHaveLength(1);
        expect(items[0]).toMatchObject({ state: 'denied' });
    });

    it('parses an SSE block', () => {
        expect(parseSseBlock('event: text\ndata: {"type":"text","text":"a"}')).toEqual({ type: 'text', text: 'a' });
        expect(parseSseBlock(': keep-alive')).toBeUndefined();
    });
});
