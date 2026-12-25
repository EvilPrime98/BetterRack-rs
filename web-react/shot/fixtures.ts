import type {
    IBookmarksResponse,
    IComicLSCache,
    ILibraryPage,
    ILibraryResponseItem,
    IReadResponse,
    IReadingResponse,
    IRecentlyAddedResponse,
    TIdentifyLibraryStatus,
} from '../src/library.types';
import type { IAppSettings, IMetronStatus } from '../src/settings.types';
import type { IPullEntry, IStoreBookmark, IStorePost } from '../src/store.types';
import type { IDownloaded } from '../src/services/downloaded.service';
import type { IServerUpdateInfo } from '../src/services/server-info.service';
import type { TJobStatus } from '../src/services/store.service';

const NOW = Date.UTC(2026, 0, 15);

function comic(uid: string, name: string, parentId = ''): ILibraryResponseItem {
    const path = `D:/Comics/${name}.cbz`;
    return { uid, name, parentId, did: false, path, createdAt: NOW, identified: false };
}

const folder: ILibraryResponseItem = {
    uid: 'f1',
    name: 'Saga',
    parentId: '',
    did: true,
    path: 'D:/Comics/Saga',
    createdAt: NOW,
};

const comics = [
    comic('c1', 'Saga 001'),
    comic('c2', 'A Very Long Comic Title That Has To Truncate Somewhere 001'),
    comic('c3', 'Saga 002', folder.uid),
];

const library: ILibraryPage = {
    groups: [{ uid: 'g1', name: 'Comics', path: 'D:/Comics', entries: [folder, ...comics] }],
    total: comics.length + 1,
    limit: 100,
    offset: 0,
    hasMore: false,
};

const settings: IAppSettings = {
    outputDirs: ['D:/Comics', 'D:/Comics/DC Universe/Collected Editions and One-Shots'],
    apiUrl: 'https://example.com/wp-json/wp/v2',
    downloadDir: 'D:/Comics/Downloads',
    identifySource: 'wiki',
    rescanOnStartup: false,
    rotatingFetch: false,
};

const comicData: Record<string, IComicLSCache> = {
    c1: { rating: 4, currentPage: 5, readPer: 40, read: false },
    c2: { rating: 0, currentPage: 0, readPer: 100, read: true },
};

const posts: IStorePost[] = [1, 2, 3, 4].map((id) => ({
    id,
    title: `Store comic ${id}`,
    link: `https://example.com/${id}`,
    uploadDate: new Date(NOW).toISOString(),
}));

const recent: IRecentlyAddedResponse = { items: comics, windowHours: 24, generatedAt: NOW };
const reading: IReadingResponse = { items: [comics[0]], generatedAt: NOW };
const read: IReadResponse = {
    error: false,
    message: '',
    title: 'Saga 001',
    pages: ['1', '2', '3'],
};
const pageBookmarks: IBookmarksResponse = { error: false, message: '', bookmarks: [] };
const identifyStatus: TIdentifyLibraryStatus = { state: 'idle' };
const metron: IMetronStatus = { keySet: false, paused: null };
const downloaded: IDownloaded = { ids: [1], paths: { '1': comics[0].path } };
const storeBookmarks: IStoreBookmark[] = [];
const pullList: IPullEntry[] = [];
const jobs: TJobStatus[] = [];
const update: IServerUpdateInfo = {
    current: '1.0.0',
    latest: '1.0.0',
    updateAvailable: false,
    url: null,
};

const oracleStatus = {
    configured: true,
    provider: 'openai',
    baseUrl: '',
    model: 'gpt-4o-mini',
    systemPrompt: '',
    readOnly: false,
    hasKey: true,
    admin: true,
};

const oracleConversation = {
    id: 'c1',
    title: 'how much Batman is there in my library?',
    createdAt: 1,
    updatedAt: 2,
    messages: [
        { role: 'user', text: 'how much Batman is there in my library?' },
        {
            role: 'assistant',
            text: '',
            calls: [
                { id: 't1', name: 'library_by_series', args: { limit: 30, offset: 0 } },
                { id: 't2', name: 'library_index', args: {} },
                { id: 't3', name: 'library_by_series', args: { limit: 30, offset: 30 } },
            ],
        },
        {
            role: 'tool',
            results: [
                { callId: 't1', name: 'library_by_series', content: '{}', state: 'done' },
                { callId: 't2', name: 'library_index', content: '{}', state: 'done' },
                { callId: 't3', name: 'library_by_series', content: '{}', state: 'done' },
            ],
        },
        {
            role: 'assistant',
            text: '**In the Batman folder:** about 41 volumes.\n- **Classic run:** *Batman Vol.1* #1-400, in three big files.\n- **Modern era:**\n  - Chip Zdarsky, v1-v7 (`Batman_2022`).\n\nThis count is a minimum.',
            calls: [],
        },
    ],
};

export const FIXTURES: Record<string, unknown> = {
    '/api/oracle/status': oracleStatus,
    '/api/oracle/conversations': [{ id: 'c1', title: oracleConversation.title, updatedAt: 2 }],
    '/api/oracle/conversations/c1': oracleConversation,
    '/api/oracle/approvals': [
        { callId: 'a1', conversationId: 'c1', name: 'library_delete_comic', args: { path: 'Batman/Batman Vol.1 #1.cbz' } },
    ],
    '/api/library': library,
    '/api/library/by-series': library,
    '/api/library/recent': recent,
    '/api/library/reading': reading,
    '/api/library/identify/all': identifyStatus,
    '/api/settings': settings,
    '/api/metron': metron,
    '/api/comic-data': comicData,
    '/api/bookmarks': storeBookmarks,
    '/api/pull-list': pullList,
    '/api/downloaded': downloaded,
    '/api/directories': { directories: settings.outputDirs },
    '/api/comics': posts,
    '/api/downloads/jobs': { error: false, jobs },
    '/api/server/info': { version: '1.0.0' },
    '/api/server/update': update,
    '/api/server/logs': { lines: [] },
    '/read/c1': read,
    '/read/c1/bookmarks': pageBookmarks,
};

export const IMAGE_PATHS = /^\/(api\/thumbnail\/[^/]+|read\/[^/]+\/pages\/\d+)$/;
