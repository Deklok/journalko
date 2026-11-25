// Dev-only: `#set=<seriesId>&scope=<n>` opens a set straight away, so a page load can show it.

export function parseDeepLink(hash: string): { seriesId: string; scope: number } | null {
  const params = new URLSearchParams(hash.replace(/^#/, ''));
  const seriesId = params.get('set');
  if (!seriesId) return null;
  const raw = params.get('scope');
  const scope = raw !== null && /^\d+$/.test(raw) ? Number(raw) : 0;
  return { seriesId, scope };
}
