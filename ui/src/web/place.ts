// A shared profile's address: `u/Name-TAG`, and `u/Name-TAG/s/<id>` for one of its sets. `base` is what
// every address starts with.
export type Place = { riotId: string; set: string | null };

// Where a profile's address starts: in the demo after `#`, so that it stays one plain file under /demo/.
export const PLACES = import.meta.env.MODE === 'demo' ? `${import.meta.env.BASE_URL}#` : '/';
// Suggested under Find's box in the demo, so a visitor knows what to type: one who shares and one who doesn't.
// The mode itself in both: other builds then carry neither.
export const SUGGESTED = import.meta.env.MODE === 'demo' ? ['Kairo#DEMO', 'nopecat#DEMO'] : [];

export function addressOf(base: string, { riotId, set }: Place): string {
  const [name, tag] = riotId.split('#');
  return `${base}u/${encodeURIComponent(name)}-${encodeURIComponent(tag)}${set === null ? '' : `/s/${encodeURIComponent(set)}`}`;
}

export function placeAt(base: string, address: string): Place | null {
  if (!address.startsWith(base)) return null;
  const found = /^u\/([^/?#]+)-([^/?#-]+)(?:\/s\/([^/?#]+))?\/?(?:[?#]|$)/.exec(address.slice(base.length));
  if (!found) return null;
  try {
    const [name, tag, set] = found.slice(1).map((part) => (part === undefined ? null : decodeURIComponent(part)));
    return { riotId: `${name}#${tag}`, set };
  } catch {
    // Not something a browser wrote: `%` with no code after it.
    return null;
  }
}
