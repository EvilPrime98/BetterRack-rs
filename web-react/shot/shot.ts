import { existsSync, mkdirSync } from 'node:fs';
import path from 'node:path';
import { parseArgs } from 'node:util';
import puppeteer from 'puppeteer-core';
import { createServer } from 'vite';
import { FIXTURES, IMAGE_PATHS } from './fixtures.ts';

const API = 'http://mock.invalid';
const ROOT = path.resolve(import.meta.dirname, '..');
const OUT = path.join(import.meta.dirname, 'out');

const BROWSERS = [
    process.env.CHROME_PATH,
    'C:/Program Files/Google/Chrome/Application/chrome.exe',
    'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
    'C:/Program Files/Microsoft/Edge/Application/msedge.exe',
    '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
    '/usr/bin/google-chrome',
    '/usr/bin/chromium',
    '/usr/bin/chromium-browser',
];

const PLACEHOLDER =
    '<svg xmlns="http://www.w3.org/2000/svg" width="400" height="600"><rect width="400" height="600" fill="#555"/></svg>';

const { values, positionals } = parseArgs({
    allowPositionals: true,
    options: { height: { type: 'string' } },
});

const executablePath = BROWSERS.find((candidate) => candidate && existsSync(candidate));
if (!executablePath) throw new Error('No Chrome or Edge found. Set CHROME_PATH.');

const routes = (positionals.length ? positionals : ['home']).map(
    (r) => `/${r === 'home' ? '' : r.replace(/^\/+/, '')}`,
);

process.env.VITE_API_URL = API;
const server = await createServer({
    root: ROOT,
    logLevel: 'error',
    server: { host: '127.0.0.1', port: 5199 },
});

const problems = new Set<string>();

try {
    await server.listen();
    const origin = new URL(server.resolvedUrls!.local[0]).origin;
    const browser = await puppeteer.launch({ executablePath });

    try {
        mkdirSync(OUT, { recursive: true });
        const sizes = [
            { name: 'desktop', width: 1440, height: 900, isMobile: false },
            { name: 'phone', width: 390, height: 844, isMobile: true },
        ];

        for (const route of routes) {
            for (const { name, width, height, isMobile } of sizes) {
                const page = await browser.newPage();
                await page.setViewport({
                    width,
                    height: Number(values.height ?? height),
                    isMobile,
                    hasTouch: isMobile,
                });
                page.on('pageerror', (error) => problems.add(`${route}: ${String(error)}`));

                await page.setRequestInterception(true);
                page.on('request', (request) => {
                    const url = new URL(request.url());
                    if (url.origin === origin || url.protocol === 'data:')
                        return request.continue();
                    if (url.origin !== API) return request.abort();

                    const headers = {
                        'access-control-allow-origin': '*',
                        'access-control-allow-headers': '*',
                        'access-control-allow-methods': '*',
                    };
                    if (request.method() === 'OPTIONS') {
                        return request.respond({ status: 204, headers });
                    }
                    if (IMAGE_PATHS.test(url.pathname)) {
                        return request.respond({
                            headers,
                            contentType: 'image/svg+xml',
                            body: PLACEHOLDER,
                        });
                    }

                    const isProgressSave =
                        request.method() === 'PATCH' && url.pathname.startsWith('/api/comic-data/');
                    if (isProgressSave) {
                        return request.respond({
                            headers,
                            contentType: 'application/json',
                            body: '{}',
                        });
                    }

                    const isLaterPage = Number(url.searchParams.get('page')) > 1;

                    const known = request.method() === 'GET' && url.pathname in FIXTURES;
                    if (!known) problems.add(`no fixture: ${request.method()} ${url.pathname}`);
                    return request.respond({
                        status: known ? 200 : 404,
                        headers,
                        contentType: 'application/json',
                        body: JSON.stringify(
                            !known
                                ? { message: 'No fixture' }
                                : isLaterPage
                                  ? []
                                  : FIXTURES[url.pathname],
                        ),
                    });
                });

                await page.goto(`${origin}${route}`, { waitUntil: 'networkidle0' });
                await new Promise((resolve) => setTimeout(resolve, 500));

                const slug = route.slice(1).replace(/[^\w-]+/g, '-') || 'home';
                const file = path.join(OUT, `${slug}-${name}.png`);
                await page.screenshot({ path: file as `${string}.png` });
                console.log(file);
                await page.close();
            }
        }
    } finally {
        await browser.close();
    }
} finally {
    await server.close();
}

if (problems.size) {
    console.error([...problems].join('\n'));
    process.exitCode = 1;
}
