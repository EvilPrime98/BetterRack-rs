import { useEffect, useRef, useState, type ReactNode } from 'react';
import { BRButton } from '@/components/br-button/br-button';
import styles from './view-menu.module.css';

export function ViewMenu({ children }: { children: ReactNode }) {
    const rootRef = useRef<HTMLDivElement>(null);
    const [isOpen, setIsOpen] = useState(false);

    useEffect(() => {
        if (!isOpen) return;
        function onPointerDown(event: PointerEvent) {
            if (!rootRef.current?.contains(event.target as Node)) setIsOpen(false);
        }
        document.addEventListener('pointerdown', onPointerDown);
        return () => document.removeEventListener('pointerdown', onPointerDown);
    }, [isOpen]);

    return (
        <div
            ref={rootRef}
            className={styles.root}
            onKeyDown={(e) => e.key === 'Escape' && setIsOpen(false)}
        >
            <BRButton
                text="View"
                variant="secondary"
                aria-expanded={isOpen}
                onClick={() => setIsOpen(!isOpen)}
            />
            {isOpen && <div className={styles.panel}>{children}</div>}
        </div>
    );
}
