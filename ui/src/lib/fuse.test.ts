import { afterEach, describe, expect, it } from 'vitest';
import { fuseArt, fuseLabel } from './fuse';
import { setLanguage } from './i18n/lang.svelte';

describe('fuseArt', () => {
  it('knows the six fuses', () => {
    expect(fuseArt('Double Down')).toEqual({ slug: 'double-down', colour: '#6868f8' });
    expect(fuseArt('Juggernaut')).toEqual({ slug: 'juggernaut', colour: '#f83830' });
    expect(fuseArt('Freestyle')).toEqual({ slug: 'freestyle', colour: '#f8b800' });
    expect(fuseArt('2X Assist')).toEqual({ slug: '2x-assist', colour: '#00d8e0' });
    expect(fuseArt('Sidekick')).toEqual({ slug: 'sidekick', colour: '#f84878' });
    expect(fuseArt('Teamfight')).toEqual({ slug: 'teamfight', colour: '#28c838' });
  });

  it('ignores case and spaces', () => {
    expect(fuseArt('double  DOWN')?.slug).toBe('double-down');
    expect(fuseArt(' 2x assist ')?.slug).toBe('2x-assist');
    expect(fuseArt('Team Fight')?.slug).toBe('teamfight');
  });

  it('returns null for a name it does not know', () => {
    expect(fuseArt('Tag Team')).toBeNull();
    expect(fuseArt('')).toBeNull();
    expect(fuseArt('constructor')).toBeNull();
  });
});

describe('fuseLabel', () => {
  afterEach(() => setLanguage('en'));

  it('I18N-keys: fuse names follow the language; the art keeps its English key', () => {
    setLanguage('es');
    expect([fuseLabel('Double Down'), fuseLabel('2X Assist'), fuseLabel('Teamfight')], 'fuse names read Spanish').toEqual(['Dúo dinámico', 'Asistencia x2', 'Pelea en equipo']);
    expect(fuseLabel('Fuse desconocido')).toBe('Fuse desconocido');
    setLanguage('en');
    expect(fuseLabel('Double Down')).toBe('Double Down');
  });
});
