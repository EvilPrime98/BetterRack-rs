import type { ReactNode } from 'react';
import { BRButton } from '@/components/br-button/br-button';
import { useReadTypesContext } from '@/context/ReadTypesContext.hooks';
import styles from './empty-note.module.css';

export function EmptyNote({
    className,
    children,
    action,
}: {
    className: string;
    children: ReactNode;
    action?: { label: string; run: () => void };
}) {
    return (
        <div className={[className, styles.note].join(' ')}>
            {children}
            {action && <BRButton text={action.label} variant="secondary" onClick={action.run} />}
        </div>
    );
}

export function FilteredOutNote({ className }: { className: string }) {
    const { set } = useReadTypesContext();
    return (
        <EmptyNote className={className} action={{ label: 'Show all', run: () => set('all') }}>
            No comics match this filter.
        </EmptyNote>
    );
}
