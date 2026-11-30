import type { Words } from './i18n/en';

// The update strip's button: `Updating...` and off while an install runs. The window marks the offer
// installing as soon as it asks, and every later shell answer says what the app holds.
export function installButton(installing: boolean, w: Words): { label: string; disabled: boolean } {
  return { label: installing ? w.updating : w.installRestart, disabled: installing };
}
