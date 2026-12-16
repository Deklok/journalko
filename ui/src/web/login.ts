// How the site this build is for signs people in: `access` (Cloudflare Access, an invited email) or `riot` (Riot sign-in).
// The site's own builds are given VITE_LOGIN, LOGIN in crates/web/wrangler.toml; the app, dev and tests are `access`.
// A literal at build time, so a build holds only the texts of its own.
export const LOGIN: 'access' | 'riot' = import.meta.env.VITE_LOGIN === 'riot' ? 'riot' : 'access';

// Riot's sign-in, coming back to where they are.
export function signInAt(at: { pathname: string; search: string; hash: string }): string {
  return `/auth/riot/start?back=${encodeURIComponent(at.pathname + at.search + at.hash)}`;
}
