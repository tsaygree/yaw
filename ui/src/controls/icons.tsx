import type { JSX } from 'solid-js';

// The mockup's line icons: a 16-unit grid drawn in the text color.
function Icon(props: { size: number; children: JSX.Element }) {
  return (
    <svg
      width={props.size}
      height={props.size}
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      stroke-width="1.25"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      {props.children}
    </svg>
  );
}

export function Chevron(props: { size?: number }) {
  return (
    <Icon size={props.size ?? 12}>
      <path d="M4 6l4 4 4-4" />
    </Icon>
  );
}

export function Sun(props: { size?: number }) {
  return (
    <Icon size={props.size ?? 16}>
      <circle cx="8" cy="8" r="2.9" />
      <path d="M8 1.6v1.5M8 12.9v1.5M1.6 8h1.5M12.9 8h1.5M3.5 3.5l1.05 1.05M11.45 11.45l1.05 1.05M3.5 12.5l1.05-1.05M11.45 4.55l1.05-1.05" />
    </Icon>
  );
}

export function Moon(props: { size?: number }) {
  return (
    <Icon size={props.size ?? 16}>
      <path d="M13.4 9.7A5.6 5.6 0 0 1 6.3 2.6a5.6 5.6 0 1 0 7.1 7.1z" />
    </Icon>
  );
}
