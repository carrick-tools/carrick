import { warmth } from 'fixture-tone';

function label(open: boolean) {
  return open ? 'on' : 'off';
}

export function switchLabel(open: boolean) {
  return { label: label(open), open };
}

export function toneOf(open: boolean) {
  return { tone: warmth(open), open };
}

export function pickMode(flag: boolean, next: string) {
  const state = { current: 'fast' };
  if (flag) state.current = next;
  return { state };
}
