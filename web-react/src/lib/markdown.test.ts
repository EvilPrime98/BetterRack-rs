import { describe, expect, it } from 'vitest';
import { parseBlocks, parseInline } from './markdown';

describe('parseInline', () => {
    it('marks bold, italic and code and keeps stray stars literal', () => {
        const text = (s: ReturnType<typeof parseInline>) => s.map((x) => x.text).join('');
        const spans = parseInline('a **b** *c* `d` 2*3 *x');
        expect(text(spans)).toBe('a b c d 2*3 *x');
        expect(spans.filter((s) => s.mark).map((s) => [s.text, s.mark])).toEqual([
            ['b', 'bold'],
            ['c', 'italic'],
            ['d', 'code'],
        ]);
    });

    it('nests italic in bold', () => {
        expect(parseInline('**a *b* c**').map((s) => s.mark)).toEqual(['bold', 'italic', 'bold']);
    });
});

describe('parseBlocks', () => {
    it('splits headings, paragraphs, nested bullets and fences', () => {
        expect(parseBlocks('# T\nline one\nline two\n\n- a\n  - b\n```\nx\n- y\n```\n- tail')).toEqual([
            { kind: 'heading', text: 'T' },
            { kind: 'para', text: 'line one line two' },
            { kind: 'bullet', depth: 0, text: 'a' },
            { kind: 'bullet', depth: 1, text: 'b' },
            { kind: 'code', text: 'x\n- y' },
            { kind: 'bullet', depth: 0, text: 'tail' },
        ]);
    });
});
