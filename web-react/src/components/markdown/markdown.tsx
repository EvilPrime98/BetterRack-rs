import { parseBlocks, parseInline } from '@/lib/markdown';
import styles from './markdown.module.css';

function Inline({ text }: { text: string }) {
    return parseInline(text).map((s, i) => {
        if (s.mark === 'bold') return <strong key={i}>{s.text}</strong>;
        if (s.mark === 'italic') return <em key={i}>{s.text}</em>;
        if (s.mark === 'code') return <code key={i}>{s.text}</code>;
        return s.text;
    });
}

export function Markdown({ text }: { text: string }) {
    return (
        <div className={styles.md}>
            {parseBlocks(text).map((b, i) => {
                if (b.kind === 'heading') return <h4 key={i}><Inline text={b.text} /></h4>;
                if (b.kind === 'code') return <pre key={i}>{b.text}</pre>;
                if (b.kind === 'bullet')
                    return (
                        <div key={i} className={styles.bullet} style={{ paddingLeft: 8 + 16 * b.depth }}>
                            <span>•</span>
                            <span><Inline text={b.text} /></span>
                        </div>
                    );
                return <p key={i}><Inline text={b.text} /></p>;
            })}
        </div>
    );
}
