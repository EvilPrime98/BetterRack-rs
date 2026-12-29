import { createShortcutRegistry } from '../lib/shortcuts';
import { toggleFullscreen } from './fullscreen.service';

export const SHORTCUTS = createShortcutRegistry();

export function registerGlobalShortcuts(): () => void {
    const unregister = SHORTCUTS.register([
        { key: 'ArrowLeft', alt: true, handler: () => window.history.back() },
        { key: 'ArrowRight', alt: true, handler: () => window.history.forward() },
        { key: 'F11', handler: toggleFullscreen },
    ]);
    // Space presses a button reached with Tab instead of running a shortcut. Chrome calls a clicked
    // button :focus-visible as soon as a key goes down, so ask when it takes focus.
    let tabbedTo: EventTarget | null = null;
    const onFocusIn = (e: FocusEvent) => {
        const el = e.target as Element;
        tabbedTo = el.matches('button:focus-visible') ? el : null;
    };
    const onKeydown = (e: KeyboardEvent) => {
        if (e.key === ' ' && e.target === tabbedTo) return;
        SHORTCUTS.handle(e);
    };
    window.addEventListener('focusin', onFocusIn);
    window.addEventListener('keydown', onKeydown);
    return () => {
        window.removeEventListener('focusin', onFocusIn);
        window.removeEventListener('keydown', onKeydown);
        unregister();
    };
}
