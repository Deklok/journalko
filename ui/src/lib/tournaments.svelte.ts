import type { Startgg } from './types';

// Whether a start.gg profile is connected, and how the search for its sets is going.
export const tournaments = $state({ there: false, looking: false, trouble: false });

export function connected(startgg?: Startgg | null): void {
  const profile = startgg && !startgg.unknown ? startgg : null;
  Object.assign(tournaments, { there: profile !== null, looking: profile?.looking ?? false, trouble: profile?.trouble ?? false });
}
