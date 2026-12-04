import { createRoot } from 'react-dom/client';
import './main.css';
import { Providers } from './Providers';
import { ErrorBoundary } from './ErrorBoundary';
import { App } from './App';
import { registerBackButton } from './services/back-button.service';
import { registerLeaveGuard } from './services/download-guard.service';
import { registerGlobalShortcuts } from './services/shortcuts.service';
import { initApiKey } from './services/server-config.service';

registerBackButton();
registerLeaveGuard();
registerGlobalShortcuts();

initApiKey()
    .catch((e) => console.error('could not read the server key', e))
    .finally(() => {
        createRoot(document.getElementById('root')!).render(
            <Providers>
                <ErrorBoundary>
                    <App />
                </ErrorBoundary>
            </Providers>,
        );
    });
