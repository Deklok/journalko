import { build, type Rollup } from 'vite';
import { describe, expect, it, vi } from 'vitest';

async function bundle(mode: string): Promise<string> {
  // The tests run as a development build; what is shipped is not one.
  vi.stubEnv('NODE_ENV', 'production');
  const { output } = (await build({ mode, logLevel: 'silent', build: { write: false } })) as Rollup.RollupOutput;
  return output.map((part) => (part.type === 'chunk' ? part.code : String(part.source))).join('\n');
}

// What only the demo has: its players, in its site in the page.
const DEMO = ['YourName#DEMO', 'Kairo#DEMO'];
const NOINDEX = '<meta name="robots" content="noindex" />';

// The bundle itself is never printed: it is a megabyte.
const inIt = (bundle: string, what: string) => [what, bundle.includes(what)];

describe('ONE-seam: what each build carries', () => {
  it('ONE-seam: the app’s build has no part of the web', async () => {
    const app = await bundle('production');
    expect(inIt(app, 'history_page')).toEqual(['history_page', true]);
    for (const web of ['/api/', 'x-journalko', '/cdn-cgi/', 'opaqueredirect', 'popstate', ...DEMO]) expect(inIt(app, web)).toEqual([web, false]);
  }, 120_000);

  it('ONE-seam: the web’s build asks its own site, and has no sample data', async () => {
    const web = await bundle('web');
    for (const own of ['/api/', '/app/assets/', '/app/faces/', '/app/busts/']) expect(inIt(web, own)).toEqual([own, true]);
    for (const sample of ['YourName#MX1', '"seriesId"', '"series_id"', NOINDEX, ...DEMO]) expect(inIt(web, sample)).toEqual([sample, false]);
  }, 120_000);

  it('TEXT-pick: a build holds the demo line of its own LOGIN only', async () => {
    const ACCESS = 'Once this is open to everyone';
    const RIOT = 'To keep your own journal here';
    const access = await bundle('web');
    expect([inIt(access, ACCESS), inIt(access, RIOT)]).toEqual([[ACCESS, true], [RIOT, false]]);
    vi.stubEnv('VITE_LOGIN', 'riot');
    const riot = await bundle('web');
    vi.unstubAllEnvs();
    expect([inIt(riot, ACCESS), inIt(riot, RIOT), inIt(riot, '/auth/riot/start')]).toEqual([[ACCESS, false], [RIOT, true], ['/auth/riot/start', true]]);
  }, 240_000);

  it('DEMO-sealed: the demo’s build answers in the page and never asks the site', async () => {
    const demo = await bundle('demo');
    expect(inIt(demo, '/api/')).toEqual(['/api/', false]);
    expect(inIt(demo, NOINDEX)).toEqual([NOINDEX, true]);
    for (const own of ['/demo/assets/', '/demo/faces/', '/demo/busts/', ...DEMO]) expect(inIt(demo, own)).toEqual([own, true]);
  }, 120_000);
});
