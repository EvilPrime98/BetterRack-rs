import { Notyf } from 'notyf';
import 'notyf/notyf.min.css';

const DURATION = { success: 2500, error: 5000 };
const LINGER_AFTER_LEAVE = 1500;
/** On touch, `:hover` sticks after a tap and would hold the toast open. */
const HELD = matchMedia('(hover: hover)').matches ? ':hover, :focus-within' : ':focus-within';

const notyf = new Notyf({
    // Notyf cannot pause its own timer, so `show` closes the toasts.
    duration: 0,
    ripple: false,
    dismissible: true,
    position: { x: 'center', y: 'top' },
    types: [
        {
            type: 'success',
            background: 'var(--bg-panel)',
            icon: false,
            className: 'toast toast-success',
        },
        {
            type: 'error',
            background: 'var(--bg-panel)',
            icon: false,
            className: 'toast toast-error',
        },
    ],
});

function show(kind: keyof typeof DURATION, message: string) {
    const notification = notyf[kind](message);
    const card = document.querySelector('.notyf')?.lastElementChild;
    card?.querySelector('.notyf__dismiss-btn')?.setAttribute('aria-label', 'Dismiss');

    const close = () => {
        if (card?.matches(HELD)) setTimeout(close, LINGER_AFTER_LEAVE);
        else notyf.dismiss(notification);
    };
    setTimeout(close, DURATION[kind]);
}

export const toast = {
    success: (message: string) => show('success', message),
    error: (message: string) => show('error', message),
};
