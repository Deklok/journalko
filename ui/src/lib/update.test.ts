import { describe, expect, it } from 'vitest';
import { en } from './i18n/en';
import { es } from './i18n/es';
import { installButton } from './update';
import strip from '../components/UpdateStrip.svelte?raw';

describe('update strip', () => {
  it('UI-strip: says the agreed words in both languages', () => {
    expect([en.updateReady('0.9.9'), en.installRestart, en.updating, en.later]).toEqual([
      'JournalKO 0.9.9 is ready.',
      'Install and restart',
      'Updating...',
      'Later',
    ]);
    expect([es.updateReady('0.9.9'), es.installRestart, es.updating, es.later]).toEqual([
      'JournalKO 0.9.9 ya está disponible.',
      'Instalar y reiniciar',
      'Actualizando...',
      'Más tarde',
    ]);
  });

  it('UI-strip: the button disables while installing', () => {
    expect(installButton(false, en)).toEqual({ label: 'Install and restart', disabled: false });
    expect(installButton(true, en)).toEqual({ label: 'Updating...', disabled: true });
    expect(installButton(true, es)).toEqual({ label: 'Actualizando...', disabled: true });
  });

  it('UI-strip: the strip only calls the app through its props', () => {
    expect(strip).not.toMatch(/invoke|plugin-updater/);
  });
});
