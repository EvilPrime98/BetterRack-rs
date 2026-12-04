import { useEffect, useState } from 'react';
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

const SOURCE_TIP =
    'Only the chosen source is used. Comics already identified keep their metadata until you re-identify them.';

const STRETCH_PAGES_TIP =
    'In horizontal reading modes, slightly stretch pages that nearly match the screen, hiding the side strips. Applies immediately.';

const TAP_TO_TURN_TIP =
    'In horizontal reading modes, a tap on a side third of the screen turns the page. Applies immediately.';

const ROTATING_FETCH_TIP =
    'Send every download through the rotating fetch (changing identity per attempt). When off, only PixelDrain hosts use it.';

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
        <section className={styles.section}>
            <h2 className={styles.sectionTitle}>Server</h2>

            <p className={styles.serverUrl}>
                {getStoredServerUrl() ||
                    (isOnDeviceServer() ? 'This device' : 'No server configured')}
            </p>

            <p className={styles.serverKind}>
                {remote ? 'Remote server' : 'Local server started by BetterRack'}
            </p>

            <div className={styles.buttonRow}>
                <BRButton
                    text="Change server"
                    variant="secondary"
                    onClick={() => useServerModalStore.getState().openServerModal()}
                />

                {remote && (
                    <BRButton text="Unlink server" variant="secondary" onClick={onUnlinkServer} />
                )}
            </div>
        </section>
    );
}

function DownloadsSection({ draft, setDraft }: { draft: SettingsDraft; setDraft: SetDraft }) {
    return (
        <section className={styles.section}>
            <div className={styles.fieldGroup}>
                <h2 className={styles.sectionTitle}>Downloads</h2>

                <div className={styles.field}>
                    <label className={styles.label} htmlFor="settings-downloadDir">
                        Download folder
                    </label>

                    <div className={styles.addRow}>
                        <input
                            id="settings-downloadDir"
                            type="text"
                            className={styles.input}
                            placeholder="/path/to/downloads"
                            value={draft.downloadDir ?? ''}
                            onChange={(e) =>
                                setDraft((d) => ({ ...d, downloadDir: e.target.value }))
                            }
                        />
                    </div>
                </div>

                <div className={styles.tipWrap} title={ROTATING_FETCH_TIP}>
                    <BRCheckbox
                        text="Rotate identity"
                        checked={draft.rotatingFetch}
                        onChange={(e) => {
                            const checked = e.currentTarget.checked;
                            setDraft((d) => ({ ...d, rotatingFetch: checked }));
                        }}
                    />
                </div>
            </div>
        </section>
    );
}

function StoreSection({ setDraft }: { setDraft: SetDraft }) {
    return (
        <section className={styles.section}>
            <div className={styles.fieldGroup}>
                <h2 className={styles.sectionTitle}>Store configuration</h2>

                <TextField
                    fieldKey="apiUrl"
                    label="API URL"
                    placeholder="https://example.com/wp-json/wp/v2"
                    onChange={(e) =>
                        setDraft((d) => ({ ...d, apiUrl: (e.target as HTMLInputElement).value }))
                    }
                />
            </div>
        </section>
    );
}

function LibraryFoldersSection({ outputDirs }: { outputDirs: string[] }) {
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
        <section className={`${styles.section}`}>
            <h2 className={styles.sectionTitle}>Library folders</h2>

            <ul className={styles.folderList}>
                {outputDirs.length === 0 ? (
                    <li className={styles.empty}>No library folders configured yet.</li>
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
                    <BRButton text="Add Folder" onClick={onPickFolder} />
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

                        <BRButton text="Add Folder" onClick={onAddFolder} />
                    </>
                )}
            </div>

            <p className={styles.errorText}>{folderError}</p>
        </section>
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
        <section className={styles.section}>
            <div className={styles.fieldGroup}>
                <h2 className={styles.sectionTitle}>Identification</h2>

                <div className={styles.fieldGroup}>
                    <div className={styles.field} title={SOURCE_TIP}>
                        <span id="identify-source-label" className={styles.label}>
                            Identify comics with
                        </span>

                        <BRDropdown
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
                            onChange={(identifySource) =>
                                setDraft((d) => ({ ...d, identifySource }))
                            }
                        />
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

                        <p className={metron.paused ? styles.errorText : styles.empty}>{keyNote}</p>
                    </div>

                    <div className={styles.buttonRow}>
                        <BRButton
                            variant="secondary"
                            text="Re-identify all"
                            onClick={onReidentifyAll}
                        />
                    </div>
                </div>

                <BRCheckbox
                    text="Re-scan on start up"
                    checked={draft.rescanOnStartup}
                    onChange={(e) => {
                        const checked = e.currentTarget.checked;
                        setDraft((d) => ({ ...d, rescanOnStartup: checked }));
                    }}
                />
            </div>
        </section>
    );
}

function PrefSection({
    title,
    pref,
    text,
    tip,
}: {
    title: string;
    pref: 'stretchPages' | 'tapToTurn';
    text: string;
    tip: string;
}) {
    const checked = useUserPrefStore((s) => s.pref[pref]);

    return (
        <section className={styles.section}>
            <div className={styles.fieldGroup}>
                <h2 className={styles.sectionTitle}>{title}</h2>

                <div className={styles.tipWrap} title={tip}>
                    <BRCheckbox
                        text={text}
                        checked={checked}
                        onChange={(e) =>
                            useUserPrefStore.getState().setPref({ [pref]: e.currentTarget.checked })
                        }
                    />
                </div>
            </div>
        </section>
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
            <section className={styles.page}>
                <header className={styles.header}>
                    <h1 className={styles.title}>Settings</h1>

                    <div className={styles.headerActions}>
                        <p className={styles.errorText}>{settingsError}</p>

                        <BRButton text="Save" onClick={onSave} />
                    </div>
                </header>

                <div className={styles.grid}>
                    <div className={styles.column}>
                        <ServerSection />
                        <DownloadsSection draft={draft} setDraft={setDraft} />
                        <StoreSection setDraft={setDraft} />
                    </div>

                    <div className={styles.column}>
                        <LibraryFoldersSection outputDirs={settings.outputDirs} />
                        <IdentificationSection draft={draft} setDraft={setDraft} />
                        <PrefSection
                            title="Reader"
                            pref="stretchPages"
                            text="Stretch pages to fill the screen"
                            tip={STRETCH_PAGES_TIP}
                        />
                        <PrefSection
                            title="Controls"
                            pref="tapToTurn"
                            text="Tap left or right side to turn the page"
                            tip={TAP_TO_TURN_TIP}
                        />
                    </div>
                </div>
            </section>
        </Layout>
    );
}
