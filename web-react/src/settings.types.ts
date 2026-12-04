export type TIdentifySource = 'wiki' | 'metron' | 'comicinfo';

export interface IMetronStatus {
    keySet: boolean;
    paused: string | null;
}

export interface IAppSettings {
    outputDirs: string[];
    apiUrl: string;
    downloadDir: string;
    identifySource: TIdentifySource;
    rescanOnStartup: boolean;
    rotatingFetch: boolean;
}

export type TFieldKey = 'apiUrl' | 'downloadDir';
