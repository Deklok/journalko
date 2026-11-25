// Which icon a lobby name gets. Only the two lobbies the app knows; any other text has none.

export type ModeKind = 'private' | 'casual';

export function modeKind(text: string | null): ModeKind | null {
  const t = (text ?? '').trim().toLowerCase();
  if (t === 'private') return 'private';
  if (t === 'casual') return 'casual';
  return null;
}
