import { afterEach, describe, expect, it, vi } from 'vitest';
import { en } from './en';
import { es } from './es';

// The shape of a table: every key, how long each list is, which entries take values.
function shape(o: unknown): unknown {
  if (typeof o === 'function') return 'fn';
  if (Array.isArray(o)) return o.map(shape);
  if (o && typeof o === 'object') return Object.fromEntries(Object.keys(o).sort().map((k) => [k, shape((o as Record<string, unknown>)[k])]));
  // A text that one language leaves out (null) is still text.
  return o === null ? 'string' : typeof o;
}

describe('I18N-keys', () => {
  it('I18N-keys: every en key has an es value of the same kind', () => {
    expect(shape(es)).toEqual(shape(en));
  });

  it('I18N-keys: the worked example reads Spanish', () => {
    expect(es.outcome.win).toBe('VICTORIA');
    expect(es.trackingSince('20 nov 2025')).toBe('Registrando desde el 20 nov 2025');
    expect(es.noGamesWith('Lux', '7d')).toBe('Sin partidas con Lux en los últimos 7 días.');
    expect(es.firstLegal).toBe(en.firstParagraphs[0]);
  });
});

describe('I18N-boot', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.resetModules();
  });

  it('I18N-boot: the window mounts in the injected language', async () => {
    vi.stubGlobal('window', { __JOURNALKO_LANG__: 'es', location: { hash: '' } });
    const { language, t } = await import('./lang.svelte');
    expect(language.current).toBe('es');
    expect(t().tabs.history).toBe('Historial');
  });

  it('I18N-boot: a switch made in this window outlives a page reload', async () => {
    vi.stubGlobal('window', { __JOURNALKO_LANG__: 'es', location: { hash: '' }, sessionStorage: { getItem: () => 'en' } });
    expect((await import('./lang.svelte')).language.current, 'a reload keeps the switched language').toBe('en');
  });

  it('I18N-boot: the preview takes #lang=es; anything else is English', async () => {
    vi.stubGlobal('window', { location: { hash: '#lang=es' } });
    expect((await import('./lang.svelte')).language.current).toBe('es');
    vi.resetModules();
    vi.stubGlobal('window', { __JOURNALKO_LANG__: 'fr', location: { hash: '' } });
    expect((await import('./lang.svelte')).language.current).toBe('en');
  });
});

describe('I18N-switch: switchLanguage', () => {
  it('I18N-switch: tells the app, then switches; a failed call still switches', async () => {
    const { language, switchLanguage } = await import('./lang.svelte');
    const told: string[] = [];
    await switchLanguage('es', async (l) => void told.push(l));
    expect([told, language.current]).toEqual([['es'], 'es']);
    await switchLanguage('en', async () => {
      throw 'gone';
    });
    expect(language.current).toBe('en');
  });
});
