export function MetronIcon({
    size = 16,
    color = 'currentColor',
}: {
    size?: number;
    color?: string;
} = {}) {
    return (
        <svg
            width={size}
            height={size}
            viewBox="0 0 24 24"
            xmlns="http://www.w3.org/2000/svg"
            aria-hidden="true"
            focusable="false"
        >
            <text
                x="12"
                y="18"
                textAnchor="middle"
                fontFamily="var(--font-sans, sans-serif)"
                fontSize="18"
                fontWeight="800"
                fill={color}
            >
                M
            </text>
        </svg>
    );
}
