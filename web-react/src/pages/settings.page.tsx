import { useEffect, useId, useState, type ReactNode } from 'react';
import styles from './settings.page.module.css';
import { Layout } from '@/layout';
import { useSettingsStore } from '@/stores/settings.store';
import type { IAppSettings, IMetronStatus } from '@/settings.types';
import { getMetronStatus, removeMetronKey, saveMetronKey } from '@/services/metron.service';
import { BRDropdown } from '@/components/br-dropdown/br-dropdown';
import { TextField } from '@/components/text-field/text-field';
import { LibraryFolderRow } from '@/components/library-folder-row/library-folder-row';
import { toast } from '@/services/toast.service';
import { useDocumentTitleStore } from '@/stores/documentTitle.store';
import { BRButton } from '@/components/br-button/br-button';
import { BRCheckbox } from '@/components/br-checkbox/br-checkbox';
import {
    clearRemoteServer,
    getStoredServerUrl,
    isOnDeviceServer,
    isRemoteModeEnabled,
} from '@/services/server-config.service';
import { useLibraryStore } from '@/stores/library.store';
import { useServerModalStore } from '@/stores/serverModal.store';
import { useConfirmModalStore } from '@/stores/confirmModal.store';
import { pickLibraryFolder } from '@/services/folder-picker.service';
import { useUserPrefStore } from '@/stores/userPref.store';

type SettingsDraft = Pick<
    IAppSettings,
    'apiUrl' | 'downloadDir' | 'identifySource' | 'rescanOnStartup' | 'rotatingFetch'
>;
type SetDraft = React.Dispatch<React.SetStateAction<SettingsDraft>>;

const SOURCE_HINT =
    'Only the chosen source is used. Comics already identified keep their metadata until you re-identify them.';

const STRETCH_PAGES_HINT =
    'Slightly stretch pages that nearly match the screen, hiding the side strips.';

const FIT_WIDTH_HINT =
    'In the double page mode, make the pages as wide as the screen and scroll down to read the rest.';

const TURN_GRACE_HINT =
    'How far to scroll past the edge of the pages before they change. Applies when the pages are taller than the window.';

const TURN_GRACE_HOLD_HINT =
    'How long to wait after you stop scrolling before the pages return to their edge.';

const TURN_GRACES: [number, string][] = [
    [0, 'Off'],
    [50, 'Short'],
    [100, 'Medium'],
    [200, 'Long'],
];

const TURN_GRACE_HOLDS: [number, string][] = [
    [250, '0.25 s'],
    [500, '0.5 s'],
    [1000, '1 s'],
    [2000, '2 s'],
];

const TAP_TO_TURN_HINT = 'A tap on a side third of the screen turns the page.';

const ROTATING_FETCH_HINT =
    'Send every download through the rotating fetch (changing identity per attempt). When off, only PixelDrain hosts use it.';

function SettingsSection({
    title,
    description,
    children,
}: {
    title: string;
    description: string;
    children: ReactNode;
}) {
    const titleId = useId();

    return (
        <section className={styles.section} aria-labelledby={titleId}>
            <div className={styles.sectionHead}>
                <h2 id={titleId} className={styles.sectionTitle}>
                    {title}
                </h2>

                <p className={styles.hint}>{description}</p>
            </div>

            <div className={styles.sectionBody}>{children}</div>
        </section>
    );
}

function CheckOption({
    text,
    hint,
    checked,
    onChange,
}: {
    text: string;
    hint?: string;
    checked: boolean;
    onChange: (checked: boolean) => void;
}) {
    const hintId = useId();

    return (
        <div className={styles.option}>
            <BRCheckbox
                className={styles.check}
                text={text}
                checked={checked}
                aria-describedby={hint ? hintId : undefined}
                onChange={(e) => onChange(e.currentTarget.checked)}
            />

            {hint && (
                <p id={hintId} className={`${styles.hint} ${styles.checkHint}`}>
                    {hint}
                </p>
            )}
        </div>
    );
}

function ServerSection() {
    const remote = isRemoteModeEnabled();

    async function onUnlinkServer() {
        const confirmed = await useConfirmModalStore.getState().confirmDialog({
            title: 'Unlink server?',
            message: 'BetterRack will go back to its own local server and restart.',
            confirmLabel: 'Unlink',
        });
        if (!confirmed) return;
        await clearRemoteServer();
        window.location.reload();
    }

    return (
        <SettingsSection title="Server" description="The server this app talks to.">
            <div className={styles.serverRow}>
                <div className={styles.serverInfo}>
                    <p className={styles.serverUrl}>
                        {getStoredServerUrl() ||
                            (isOnDeviceServer() ? 'This device' : 'No server configured')}
                    </p>

                    <p className={styles.hint}>
                        {remote ? 'Remote server' : 'Local server started by BetterRack'}
                    </p>
                </div>

                <div className={styles.buttonRow}>
                    <BRButton
                        text="Change server"
                        variant="secondary"
                        onClick={() => useServerModalStore.getState().openServerModal()}
                    />

                    {remote && (
                        <BRButton
                            text="Unlink server"
                            variant="secondary"
                            onClick={onUnlinkServer}
                        />
                    )}
                </div>
            </div>
        </SettingsSection>
    );
}

function DownloadsSection({ draft, setDraft }: { draft: SettingsDraft; setDraft: SetDraft }) {
    return (
        <SettingsSection title="Downloads" description="Where and how comics are downloaded.">
            <div className={styles.field}>
                <label className={styles.label} htmlFor="settings-downloadDir">
                    Download folder
                </label>

                <input
                    id="settings-downloadDir"
                    type="text"
                    className={styles.input}
                    placeholder="/path/to/downloads"
                    value={draft.downloadDir ?? ''}
                    onChange={(e) => setDraft((d) => ({ ...d, downloadDir: e.target.value }))}
                />
            </div>

            <CheckOption
                text="Rotate identity"
                hint={ROTATING_FETCH_HINT}
                checked={draft.rotatingFetch}
                onChange={(rotatingFetch) => setDraft((d) => ({ ...d, rotatingFetch }))}
            />
        </SettingsSection>
    );
}

function StoreSection({ setDraft }: { setDraft: SetDraft }) {
    return (
        <SettingsSection title="Store configuration" description="The API the store reads from.">
            <TextField
                fieldKey="apiUrl"
                label="API URL"
                placeholder="https://example.com/wp-json/wp/v2"
                onChange={(e) =>
                    setDraft((d) => ({ ...d, apiUrl: (e.target as HTMLInputElement).value }))
                }
            />
        </SettingsSection>
    );
}

function LibrarySection({
    outputDirs,
    draft,
    setDraft,
}: {
    outputDirs: string[];
    draft: SettingsDraft;
    setDraft: SetDraft;
}) {
    const [folderError, setFolderError] = useState('');
    const [folderPath, setFolderPath] = useState('');

    function clearFolderError() {
        setFolderError('');
    }

    async function addFolder(rawValue: string) {
        const value = rawValue.trim();
        if (!value) return;
        clearFolderError();
        try {
            await useSettingsStore.getState().addLibraryFolder(value);
            setFolderPath('');
            toast.success('Folder added');
            useLibraryStore.getState().refreshLibrary({ silent: true });
        } catch (e) {
            const message =
                e instanceof Error ? e.message : 'There was an error adding the folder.';
            setFolderError(message);
            toast.error(message);
        }
    }

    function onAddFolder() {
        addFolder(folderPath);
    }

    async function onPickFolder() {
        clearFolderError();
        try {
            const path = await pickLibraryFolder();
            if (path) await addFolder(path);
        } catch (e) {
            const message = String(e);
            setFolderError(message);
            toast.error(message);
        }
    }

    return (
        <SettingsSection
            title="Library folders"
            description="Folders are added and removed right away."
        >
            <ul className={styles.folderList}>
                {outputDirs.length === 0 ? (
                    <li className={styles.folderEmpty}>No library folders configured yet.</li>
                ) : (
                    outputDirs.map((dir) => (
                        <LibraryFolderRow
                            key={dir}
                            dir={dir}
                            clearFolderError={clearFolderError}
                            setFolderError={setFolderError}
                        />
                    ))
                )}
            </ul>

            <div className={styles.addRow}>
                {isOnDeviceServer() ? (
                    <BRButton variant="secondary" text="Add Folder" onClick={onPickFolder} />
                ) : (
                    <>
                        <input
                            type="text"
                            className={styles.input}
                            placeholder="Folder path"
                            aria-label="Folder path"
                            value={folderPath}
                            onChange={(e) => setFolderPath(e.target.value)}
                            onKeyDown={(e) => {
                                if (e.key === 'Enter') onAddFolder();
                            }}
                        />

                        <BRButton variant="secondary" text="Add Folder" onClick={onAddFolder} />
                    </>
                )}
            </div>

            <p className={styles.errorText}>{folderError}</p>

            <CheckOption
                text="Re-scan on start up"
                checked={draft.rescanOnStartup}
                onChange={(rescanOnStartup) => setDraft((d) => ({ ...d, rescanOnStartup }))}
            />
        </SettingsSection>
    );
}

function IdentificationSection({ draft, setDraft }: { draft: SettingsDraft; setDraft: SetDraft }) {
    const savedSource = useSettingsStore((s) => s.settings.identifySource);
    const [metron, setMetron] = useState<IMetronStatus>({ keySet: false, paused: null });
    const [key, setKey] = useState('');
    const [isChecking, setIsChecking] = useState(false);

    useEffect(() => {
        getMetronStatus()
            .then(setMetron)
            .catch((e: Error) => toast.error(e.message));
    }, [savedSource]);

    async function onSaveKey() {
        const value = key.trim();
        if (!value || isChecking) return;
        setIsChecking(true);
        try {
            setMetron(await saveMetronKey(value));
            setKey('');
            toast.success('Metron API key saved');
            useLibraryStore.getState().identificationChanged();
        } catch (e) {
            toast.error(e instanceof Error ? e.message : 'Failed to save the key.');
        }
        setIsChecking(false);
    }

    async function onRemoveKey() {
        try {
            setMetron(await removeMetronKey());
            toast.success('Metron API key removed');
        } catch (e) {
            toast.error(e instanceof Error ? e.message : 'Failed to remove the key.');
        }
    }

    const keyNote = (() => {
        if (isChecking) return 'Checking the key…';
        if (metron.paused) return `Identification is paused. ${metron.paused}`;
        return metron.keySet
            ? 'A key is saved. Enter a new one to replace it.'
            : 'Add a key to be able to choose Metron.';
    })();

    async function onReidentifyAll() {
        const confirmed = await useConfirmModalStore.getState().confirmDialog({
            title: 'Re-identify all comics?',
            message:
                'This will re-run identification for every comic in your library, overwriting any existing matches.',
            confirmLabel: 'Re-identify',
        });
        if (!confirmed) return;
        useLibraryStore.getState().reidentifyAll();
    }

    return (
        <SettingsSection title="Identification" description="Where comic metadata comes from.">
            <div className={styles.field}>
                <span id="identify-source-label" className={styles.label}>
                    Identify comics with
                </span>

                <BRDropdown
                    className={styles.dropdown}
                    aria-labelledby="identify-source-label"
                    value={draft.identifySource}
                    options={[
                        { value: 'wiki', label: 'Wiki' },
                        {
                            value: 'metron',
                            label: 'Metron',
                            disabled: !metron.keySet && savedSource !== 'metron',
                        },
                        { value: 'comicinfo', label: 'ComicInfo.xml' },
                    ]}
                    onChange={(identifySource) => setDraft((d) => ({ ...d, identifySource }))}
                />

                <p className={styles.hint}>{SOURCE_HINT}</p>
            </div>

            <div className={styles.field}>
                <label className={styles.label} htmlFor="metron-key">
                    Metron API key
                </label>

                <div className={styles.addRow}>
                    <input
                        id="metron-key"
                        type="password"
                        autoComplete="off"
                        className={styles.input}
                        placeholder={metron.keySet ? 'Key saved' : 'Metron API key'}
                        value={key}
                        onChange={(e) => setKey(e.target.value)}
                        onKeyDown={(e) => {
                            if (e.key === 'Enter') onSaveKey();
                        }}
                    />

                    <BRButton variant="secondary" text="Save key" onClick={onSaveKey} />

                    {metron.keySet && (
                        <BRButton variant="secondary" text="Remove" onClick={onRemoveKey} />
                    )}
                </div>

                <p className={metron.paused ? styles.errorText : styles.hint}>{keyNote}</p>
            </div>

            <div className={styles.buttonRow}>
                <BRButton variant="secondary" text="Re-identify all" onClick={onReidentifyAll} />
            </div>
        </SettingsSection>
    );
}

function PrefChoice({
    label,
    hint,
    options,
    value,
    onChange,
}: {
    label: string;
    hint: string;
    options: [number, string][];
    value: number;
    onChange: (value: number) => void;
}) {
    return (
        <div className={styles.field}>
            <span className={styles.label}>{label}</span>
            <div className={styles.buttonRow} role="group" aria-label={label}>
                {options.map(([option, text]) => (
                    <BRButton
                        key={option}
                        variant={option === value ? 'classic' : 'secondary'}
                        text={text}
                        aria-pressed={option === value}
                        // Keeps unit symbols as written.
                        style={{ textTransform: 'none' }}
                        onClick={() => onChange(option)}
                    />
                ))}
            </div>
            <p className={styles.hint}>{hint}</p>
        </div>
    );
}

function ReadingSection() {
    const fitWidth = useUserPrefStore((s) => s.pref.fitWidth);
    const turnGracePx = useUserPrefStore((s) => s.pref.turnGracePx);
    const turnGraceHoldMs = useUserPrefStore((s) => s.pref.turnGraceHoldMs);
    const stretchPages = useUserPrefStore((s) => s.pref.stretchPages);
    const tapToTurn = useUserPrefStore((s) => s.pref.tapToTurn);

    return (
        <SettingsSection
            title="Reading"
            description="For horizontal and double page modes. Changes apply immediately."
        >
            <CheckOption
                text="Stretch pages to fill the screen"
                hint={STRETCH_PAGES_HINT}
                checked={stretchPages}
                onChange={(checked) =>
                    useUserPrefStore.getState().setPref({ stretchPages: checked })
                }
            />

            <CheckOption
                text="Fit double pages to the width of the screen"
                hint={FIT_WIDTH_HINT}
                checked={fitWidth}
                onChange={(checked) => useUserPrefStore.getState().setPref({ fitWidth: checked })}
            />

            <PrefChoice
                label="Extra scroll before changing pages"
                hint={TURN_GRACE_HINT}
                options={TURN_GRACES}
                value={turnGracePx}
                onChange={(value) => useUserPrefStore.getState().setPref({ turnGracePx: value })}
            />

            {turnGracePx > 0 && (
                <PrefChoice
                    label="Return to the edge after"
                    hint={TURN_GRACE_HOLD_HINT}
                    options={TURN_GRACE_HOLDS}
                    value={turnGraceHoldMs}
                    onChange={(value) =>
                        useUserPrefStore.getState().setPref({ turnGraceHoldMs: value })
                    }
                />
            )}

            <CheckOption
                text="Tap left or right side to turn the page"
                hint={TAP_TO_TURN_HINT}
                checked={tapToTurn}
                onChange={(checked) => useUserPrefStore.getState().setPref({ tapToTurn: checked })}
            />
        </SettingsSection>
    );
}

export function SettingsPage() {
    const settings = useSettingsStore((s) => s.settings);
    const setTitle = useDocumentTitleStore((s) => s.setTitle);
    const [settingsError, setSettingsError] = useState('');
    const [draft, setDraft] = useState<SettingsDraft>({
        apiUrl: settings.apiUrl,
        downloadDir: settings.downloadDir,
        identifySource: settings.identifySource,
        rescanOnStartup: settings.rescanOnStartup,
        rotatingFetch: settings.rotatingFetch,
    });

    const isDirty = (Object.keys(draft) as (keyof SettingsDraft)[]).some(
        (field) => draft[field] !== settings[field],
    );

    async function onSave() {
        const partial: Partial<Omit<IAppSettings, 'outputDirs'>> = { ...draft };

        setSettingsError('');

        try {
            const sourceChanged = draft.identifySource !== settings.identifySource;
            await useSettingsStore.getState().updateSettings(partial);
            if (sourceChanged) useLibraryStore.getState().identificationChanged();
            toast.success('Settings saved');
        } catch (e) {
            const message = e instanceof Error ? e.message : 'Something went wrong.';
            setSettingsError(message);
            toast.error(message);
        }
    }

    useEffect(() => {
        setTitle('Settings');
    }, [setTitle]);

    useEffect(() => {
        setDraft({
            apiUrl: settings.apiUrl,
            downloadDir: settings.downloadDir,
            identifySource: settings.identifySource,
            rescanOnStartup: settings.rescanOnStartup,
            rotatingFetch: settings.rotatingFetch,
        });
    }, [settings]);

    return (
        <Layout>
            <div className={styles.page}>
                <header className={styles.header}>
                    <div className={`${styles.measure} ${styles.headerRow}`}>
                        <h1 className={styles.title}>Settings</h1>

                        <div className={styles.headerActions}>
                            <p className={styles.errorText}>{settingsError}</p>

                            <div role="status">
                                {isDirty && !settingsError && (
                                    <span className={styles.unsaved}>Unsaved changes</span>
                                )}
                            </div>

                            <BRButton text="Save" onClick={onSave} />
                        </div>
                    </div>
                </header>

                <div className={styles.scroller}>
                    <div className={styles.measure}>
                        <LibrarySection
                            outputDirs={settings.outputDirs}
                            draft={draft}
                            setDraft={setDraft}
                        />
                        <IdentificationSection draft={draft} setDraft={setDraft} />
                        <ReadingSection />
                        <DownloadsSection draft={draft} setDraft={setDraft} />
                        <StoreSection setDraft={setDraft} />
                        <ServerSection />
                    </div>
                </div>
            </div>
        </Layout>
    );
}
