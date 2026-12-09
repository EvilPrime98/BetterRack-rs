export type Span = { text: string; mark?: 'bold' | 'italic' | 'code' };

export type Block =
    | { kind: 'heading'; text: string }
    | { kind: 'bullet'; depth: number; text: string }
    | { kind: 'para'; text: string }
    | { kind: 'code'; text: string };

const MARKS = [
    ['**', 'bold'],
    ['*', 'italic'],
    ['`', 'code'],
] as const;

export function parseInline(src: string): Span[] {
    const out: Span[] = [];
    let plain = '';
    let i = 0;
    const flush = () => {
        if (plain) out.push({ text: plain });
        plain = '';
    };
    while (i < src.length) {
        let hit = false;
        for (const [tok, mark] of MARKS) {
            if (!src.startsWith(tok, i) || /\s/.test(src[i + tok.length] ?? ' ')) continue;
            let end = src.indexOf(tok, i + tok.length + 1);
            while (end !== -1 && /\s/.test(src[end - 1])) end = src.indexOf(tok, end + 1);
            if (end === -1) continue;
            flush();
            const body = src.slice(i + tok.length, end);
            if (mark === 'code') out.push({ text: body, mark });
            else for (const s of parseInline(body)) out.push({ text: s.text, mark: s.mark ?? mark });
            i = end + tok.length;
            hit = true;
            break;
        }
        if (!hit) plain += src[i++];
    }
    flush();
    return out;
}

export function parseBlocks(src: string): Block[] {
    const out: Block[] = [];
    let code: string[] | null = null;
    let para: string[] = [];
    const flush = () => {
        if (para.length) out.push({ kind: 'para', text: para.join(' ') });
        para = [];
    };
    for (const line of src.split('\n')) {
        const t = line.trimStart();
        if (t.startsWith('```')) {
            if (code) {
                out.push({ kind: 'code', text: code.join('\n') });
                code = null;
            } else {
                flush();
                code = [];
            }
            continue;
        }
        if (code) {
            code.push(line);
            continue;
        }
        const bullet = /^[-*] (.*)$/.exec(t);
        if (!t) flush();
        else if (t.startsWith('#')) {
            flush();
            out.push({ kind: 'heading', text: t.replace(/^#+/, '').trim() });
        } else if (bullet) {
            flush();
            out.push({ kind: 'bullet', depth: Math.floor((line.length - t.length) / 2), text: bullet[1] });
        } else para.push(t);
    }
    if (code) out.push({ kind: 'code', text: code.join('\n') });
    flush();
    return out;
}
