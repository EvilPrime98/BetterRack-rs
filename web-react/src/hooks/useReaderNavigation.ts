import { useCallback, useEffect } from 'react';
import { matchPath, useLocation, useNavigate } from 'react-router-dom';

const NON_LIBRARY_PATHS = ['/settings', '/store/*', '/filters', '/new', '/reading', '/oracle'];

let lastPageOutsideReader: { idx: number; isLibrary: boolean } | undefined;

export function useTrackReaderOrigin() {
    const { pathname, search } = useLocation();

    useEffect(() => {
        if (matchPath('/:uid/reader', pathname)) return;
        lastPageOutsideReader = {
            idx: window.history.state?.idx ?? 0,
            isLibrary:
                !new URLSearchParams(search).get('search') &&
                !NON_LIBRARY_PATHS.some((path) => matchPath(path, pathname)),
        };
    }, [pathname, search]);
}

export function useReaderNavigation() {
    const navigate = useNavigate();

    const goBack = useCallback(() => {
        const delta = lastPageOutsideReader
            ? lastPageOutsideReader.idx - window.history.state?.idx
            : 0;
        if (!(delta < 0)) return void navigate('/');
        if (!lastPageOutsideReader?.isLibrary) {
            window.addEventListener('popstate', () => navigate('/'), { once: true });
        }
        window.history.go(delta);
    }, [navigate]);

    useEffect(() => {
        function onKeydown(e: KeyboardEvent) {
            if (e.key === 'Escape') goBack();
        }
        window.addEventListener('keydown', onKeydown);
        return () => window.removeEventListener('keydown', onKeydown);
    }, [goBack]);

    return { navigate, goBack };
}
