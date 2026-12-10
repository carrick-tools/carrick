export function Badge(props: { label: string; tone?: 'info' | 'warn' }) {
  return <span class={props.tone ?? 'info'}>{props.label}</span>;
}

export function badgeProps() {
  return { label: 'hi', tone: 'warn' as const };
}
