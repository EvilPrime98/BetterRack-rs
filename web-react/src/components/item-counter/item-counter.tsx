import styles from './item-counter.module.css';

export function ItemCounter({ count, className }: { count: number; className?: string }) {
    return (
        <span className={[styles.counter, className].filter(Boolean).join(' ')}>
            {count} {count === 1 ? 'comic' : 'comics'}
        </span>
    );
}
