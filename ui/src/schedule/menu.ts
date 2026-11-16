import type { PauseKind } from '../contract/generated/PauseKind';

export const PAUSE_CHOICES: readonly { kind: PauseKind; label: string }[] = [
  { kind: 'oneHour', label: 'For 1 hour' },
  { kind: 'nextSwitch', label: 'Until the next switch' },
  { kind: 'untilResumed', label: 'Until I resume' },
];

export function menuButtonKey(key: string) {
  if (key === 'ArrowDown') return 'first';
  if (key === 'ArrowUp') return 'last';
  return null;
}

export function menuKey(key: string) {
  switch (key) {
    case 'ArrowDown':
      return 'next';
    case 'ArrowUp':
      return 'previous';
    case 'Home':
      return 'first';
    case 'End':
      return 'last';
    case 'Escape':
      return 'close';
    case 'Tab':
      return 'tab';
    default:
      return null;
  }
}

export function moveIndex(
  count: number,
  index: number,
  move: 'next' | 'previous' | 'first' | 'last',
): number {
  if (count <= 0) return -1;
  if (move === 'first') return 0;
  if (move === 'last') return count - 1;
  return (index + (move === 'next' ? 1 : count - 1)) % count;
}
