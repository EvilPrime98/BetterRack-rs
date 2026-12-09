import { useCallback, useEffect, useRef, useState } from 'react';
import styles from './oracle.page.module.css';
import { Layout } from '@/layout';
import { useDocumentTitleStore } from '@/stores/documentTitle.store';
import { applyEvent, itemsFromMessages, type Item, type ToolState } from '@/lib/oracle-items';
import { Markdown } from '@/components/markdown/markdown';
import { toast } from '@/services/toast.service';
import {
    answerApproval,
    createConversation,
    deleteConversation,
    getAdminKey,
    getConversation,
    listApprovals,
    listConversations,
    oracleStatus,
    saveOracleConfig,
    sendMessage,
    setAdminKey,
    type IOracleApproval,
    type IOracleStatus,
    type IOracleSummary,
} from '@/services/oracle.service';

type Group =
    Exclude<Item, { kind: 'tool' }> | { kind: 'tools'; items: Extract<Item, { kind: 'tool' }>[] };

function groupItems(items: Item[]): Group[] {
    const out: Group[] = [];
    for (const item of items) {
        const last = out[out.length - 1];
        if (item.kind !== 'tool') out.push(item);
        else if (last?.kind === 'tools') last.items.push(item);
        else out.push({ kind: 'tools', items: [item] });
    }
    return out;
}

function argsPreview(args: unknown): string {
    if (!args || typeof args !== 'object') return '';
    const text = Object.values(args)
        .map((v) => (typeof v === 'string' ? v : JSON.stringify(v)))
        .join(' · ');
    return text.length > 28 ? `${text.slice(0, 28)}…` : text;
}

function ToolStep({ item }: { item: Extract<Item, { kind: 'tool' }> }) {
    const label: Record<ToolState, string> = {
        running: 'running…',
        pending_approval: 'waiting for approval',
        done: 'done',
        error: 'failed',
        denied: 'denied',
    };
    return (
        <details className={`${styles.tool} ${styles[item.state]}`}>
            <summary>
                <span className={styles.toolName}>{item.name}</span>
                {argsPreview(item.args) && (
                    <span className={styles.toolArgs}>{argsPreview(item.args)}</span>
                )}
                <span className={styles.toolState}>{label[item.state]}</span>
            </summary>
            <pre className={styles.pre}>{JSON.stringify(item.args, null, 2)}</pre>
            {item.content !== undefined && <pre className={styles.pre}>{item.content}</pre>}
        </details>
    );
}

function ConfigPanel({
    status,
    onSaved,
}: {
    status: IOracleStatus;
    onSaved: (s: IOracleStatus) => void;
}) {
    const [form, setForm] = useState(() => ({
        provider: status.provider,
        baseUrl: status.baseUrl,
        model: status.model,
        apiKey: '',
        readOnly: status.readOnly,
        prompt: status.systemPrompt,
    }));
    const set = <K extends keyof typeof form>(k: K, v: (typeof form)[K]) =>
        setForm((f) => ({ ...f, [k]: v }));
    const { provider, baseUrl, model, apiKey, readOnly, prompt } = form;
    const [adminKey, setAdminKeyDraft] = useState(getAdminKey());
    const [busy, setBusy] = useState(false);

    async function save() {
        setBusy(true);
        try {
            setAdminKey(adminKey.trim());
            const saved = await saveOracleConfig({
                provider,
                baseUrl,
                model,
                readOnly,
                systemPrompt: prompt,
                ...(apiKey ? { apiKey } : {}),
            });
            set('apiKey', '');
            onSaved(saved);
            toast.success('Oracle settings saved.');
        } catch (e) {
            toast.error(e instanceof Error ? e.message : 'Could not save.');
        }
        setBusy(false);
    }

    async function clearKey() {
        try {
            onSaved(await saveOracleConfig({ clearApiKey: true }));
        } catch (e) {
            toast.error(e instanceof Error ? e.message : 'Could not clear the key.');
        }
    }

    return (
        <section className={styles.config}>
            <label className={styles.field}>
                Admin key (kept on this device)
                <input
                    type="password"
                    value={adminKey}
                    onChange={(e) => setAdminKeyDraft(e.target.value)}
                    placeholder="Only if the server sets BR_ADMIN_KEY"
                />
            </label>
            {!status.admin && (
                <p className={styles.note}>Only the admin can change these settings.</p>
            )}
            <label className={styles.field}>
                Provider
                <select
                    value={provider}
                    onChange={(e) => set('provider', e.target.value as IOracleStatus['provider'])}
                >
                    <option value="">Not set</option>
                    <option value="openai">OpenAI-compatible</option>
                    <option value="anthropic">Anthropic</option>
                    <option value="claude-cli">Claude subscription (Claude Code CLI)</option>
                </select>
            </label>
            <label className={styles.field}>
                Base URL (blank for the provider default)
                <input value={baseUrl} onChange={(e) => set('baseUrl', e.target.value)} />
            </label>
            <label className={styles.field}>
                Model
                <input value={model} onChange={(e) => set('model', e.target.value)} />
            </label>
            <label className={styles.field}>
                API key ({status.hasKey ? 'set, write-only' : 'not set'})
                <input
                    type="password"
                    value={apiKey}
                    onChange={(e) => set('apiKey', e.target.value)}
                    placeholder={status.hasKey ? 'Leave blank to keep it' : ''}
                />
            </label>
            <label className={styles.check}>
                <input
                    type="checkbox"
                    checked={readOnly}
                    onChange={(e) => set('readOnly', e.target.checked)}
                />
                Read-only: Oracle can look but not change anything
            </label>
            <label className={styles.field}>
                System prompt (blank for the default)
                <textarea rows={4} value={prompt} onChange={(e) => set('prompt', e.target.value)} />
            </label>
            <div className={styles.row}>
                <button type="button" className={styles.btn} disabled={busy} onClick={save}>
                    Save
                </button>
                {status.hasKey && (
                    <button type="button" className={styles.btn} onClick={clearKey}>
                        Clear key
                    </button>
                )}
            </div>
        </section>
    );
}

export function OraclePage() {
    const setTitle = useDocumentTitleStore((s) => s.setTitle);
    const [status, setStatus] = useState<IOracleStatus>();
    const [list, setList] = useState<IOracleSummary[]>([]);
    const [current, setCurrent] = useState('');
    const [items, setItems] = useState<Item[]>([]);
    const [approvals, setApprovals] = useState<IOracleApproval[]>([]);
    const [draft, setDraft] = useState('');
    const [sending, setSending] = useState(false);
    const [error, setError] = useState('');
    const [showConfig, setShowConfig] = useState(false);
    const endRef = useRef<HTMLDivElement>(null);

    useEffect(() => setTitle('Oracle'), [setTitle]);

    const refreshList = useCallback(async () => {
        setList(await listConversations());
    }, []);

    const open = useCallback(async (id: string) => {
        setCurrent(id);
        setError('');
        const conv = await getConversation(id);
        setItems(itemsFromMessages(conv.messages));
    }, []);

    useEffect(() => {
        (async () => {
            try {
                const s = await oracleStatus();
                setStatus(s);
                setShowConfig(!s.configured);
                const all = await listConversations();
                setList(all);
                if (all[0]) await open(all[0].id);
            } catch (e) {
                setError(e instanceof Error ? e.message : 'Could not reach Oracle.');
            }
        })();
    }, [open]);

    const pollApprovals = useCallback(async () => {
        try {
            setApprovals(await listApprovals());
        } catch {
            setApprovals([]);
        }
    }, []);

    useEffect(() => {
        pollApprovals();
        const timer = setInterval(pollApprovals, 2000);
        return () => clearInterval(timer);
    }, [pollApprovals]);

    useEffect(() => {
        endRef.current?.scrollIntoView({ block: 'end' });
    }, [items, approvals]);

    async function newChat() {
        const conv = await createConversation();
        await refreshList();
        setCurrent(conv.id);
        setItems([]);
        setError('');
    }

    async function remove() {
        if (!current) return;
        await deleteConversation(current);
        const all = await listConversations();
        setList(all);
        if (all[0]) await open(all[0].id);
        else {
            setCurrent('');
            setItems([]);
        }
    }

    async function send() {
        const text = draft.trim();
        if (!text || sending) return;
        let id = current;
        if (!id) {
            id = (await createConversation()).id;
            setCurrent(id);
        }
        setDraft('');
        setError('');
        setSending(true);
        setItems((prev) => [...prev, { kind: 'user', text }]);
        try {
            await sendMessage(id, text, (event) => {
                if (event.type === 'error') setError(event.message);
                else {
                    setItems((prev) => applyEvent(prev, event));
                    if (event.type === 'tool_call' && event.state === 'pending_approval') {
                        pollApprovals();
                    }
                }
            });
        } catch (e) {
            setError(e instanceof Error ? e.message : 'Request failed.');
        }
        setSending(false);
        refreshList().catch(() => undefined);
    }

    async function answer(callId: string, approve: boolean) {
        try {
            await answerApproval(callId, approve);
        } catch (e) {
            toast.error(e instanceof Error ? e.message : 'Could not answer.');
        }
        pollApprovals();
    }

    const here = approvals.filter((a) => a.conversationId === current);
    const others = approvals.length - here.length;

    return (
        <Layout>
            <section className={styles.page}>
                <div className={styles.bar}>
                    <h1 className={styles.title}>Oracle</h1>
                    <select
                        className={styles.select}
                        aria-label="Conversation"
                        value={current}
                        onChange={(e) => open(e.target.value)}
                    >
                        {!current && <option value="">New chat</option>}
                        {list.map((c) => (
                            <option key={c.id} value={c.id}>
                                {c.title}
                            </option>
                        ))}
                    </select>
                    <button type="button" className={styles.btn} onClick={newChat}>
                        New
                    </button>
                    <button
                        type="button"
                        className={styles.btn}
                        disabled={!current}
                        onClick={remove}
                    >
                        Delete
                    </button>
                    <button
                        type="button"
                        className={styles.btn}
                        onClick={() => setShowConfig((v) => !v)}
                    >
                        Settings
                    </button>
                </div>

                {status && showConfig && <ConfigPanel status={status} onSaved={setStatus} />}

                <div className={styles.log}>
                    {items.length === 0 && !error && (
                        <p className={styles.note}>
                            Ask about your library, or tell Oracle what to do with it.
                        </p>
                    )}
                    {groupItems(items).map((g, i) =>
                        g.kind === 'tools' ? (
                            <div key={i} className={styles.tools}>
                                {g.items.map((t) => (
                                    <ToolStep key={t.callId} item={t} />
                                ))}
                            </div>
                        ) : (
                            <div
                                key={i}
                                className={g.kind === 'user' ? styles.user : styles.assistant}
                            >
                                {g.kind === 'user' ? g.text : <Markdown text={g.text} />}
                            </div>
                        ),
                    )}
                    {here.map((a) => (
                        <div key={a.callId} className={styles.approval}>
                            <p>
                                Oracle wants to run <b>{a.name}</b>
                            </p>
                            <pre className={styles.pre}>{JSON.stringify(a.args, null, 2)}</pre>
                            {status?.admin ? (
                                <div className={styles.row}>
                                    <button
                                        type="button"
                                        className={styles.btn}
                                        onClick={() => answer(a.callId, true)}
                                    >
                                        Approve
                                    </button>
                                    <button
                                        type="button"
                                        className={styles.btn}
                                        onClick={() => answer(a.callId, false)}
                                    >
                                        Deny
                                    </button>
                                </div>
                            ) : (
                                <p className={styles.note}>Only the admin can approve this.</p>
                            )}
                        </div>
                    ))}
                    {others > 0 && (
                        <p className={styles.note}>
                            {others} action{others === 1 ? '' : 's'} in other chats wait for
                            approval.
                        </p>
                    )}
                    {sending && <p className={styles.note}>Working…</p>}
                    {error && <p className={styles.error}>{error}</p>}
                    <div ref={endRef} />
                </div>

                <form
                    className={styles.composer}
                    onSubmit={(e) => {
                        e.preventDefault();
                        send();
                    }}
                >
                    <input
                        className={styles.input}
                        value={draft}
                        onChange={(e) => setDraft(e.target.value)}
                        placeholder="Ask Oracle…"
                        aria-label="Message"
                    />
                    <button
                        type="submit"
                        className={styles.btn}
                        disabled={sending || !draft.trim()}
                    >
                        Send
                    </button>
                </form>
            </section>
        </Layout>
    );
}
