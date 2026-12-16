import type { DragEvent } from 'react';
import { useLibraryStore } from '@/stores/library.store';

const DRAG_TYPE = 'application/x-br-entry';

// The payload is unreadable until the drop, so the dragged uid is also kept here.
let draggedUid = '';

export function dragSourceProps(uid: string, enabled: boolean) {
    if (!enabled) return {};
    return {
        draggable: true,
        onDragStart(e: DragEvent<HTMLElement>) {
            draggedUid = uid;
            e.dataTransfer.setData(DRAG_TYPE, uid);
            e.dataTransfer.effectAllowed = 'move';
        },
    };
}

export function dropTargetProps(uid: string, enabled: boolean) {
    if (!enabled) return {};
    return {
        onDragOver(e: DragEvent<HTMLElement>) {
            if (!e.dataTransfer.types.includes(DRAG_TYPE) || draggedUid === uid) return;
            e.preventDefault();
            e.currentTarget.dataset.dragOver = 'true';
        },
        onDragLeave(e: DragEvent<HTMLElement>) {
            if (e.currentTarget.contains(e.relatedTarget as Node | null)) return;
            delete e.currentTarget.dataset.dragOver;
        },
        onDrop(e: DragEvent<HTMLElement>) {
            delete e.currentTarget.dataset.dragOver;
            const from = e.dataTransfer.getData(DRAG_TYPE);
            if (!from || from === uid) return;
            e.preventDefault();
            void useLibraryStore.getState().moveFile(from, uid);
        },
    };
}
