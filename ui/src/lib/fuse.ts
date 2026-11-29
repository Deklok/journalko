// Fuse names the app sends, mapped to their art in /fuses/ and the colour of that art.
import { t } from './i18n/lang.svelte';

const FUSES: Record<string, { slug: string; colour: string }> = {
  doubledown: { slug: 'double-down', colour: '#6868f8' },
  juggernaut: { slug: 'juggernaut', colour: '#f83830' },
  freestyle: { slug: 'freestyle', colour: '#f8b800' },
  '2xassist': { slug: '2x-assist', colour: '#00d8e0' },
  sidekick: { slug: 'sidekick', colour: '#f84878' },
  teamfight: { slug: 'teamfight', colour: '#28c838' },
};

export function fuseArt(name: string): { slug: string; colour: string } | null {
  const key = name.toLowerCase().replace(/\s+/g, '');
  return Object.prototype.hasOwnProperty.call(FUSES, key) ? FUSES[key] : null;
}

// What a fuse is called in the window's language. The app sends the game's (English) name, which
// stays the key for the art; a fuse with no art keeps the name it was sent.
export function fuseLabel(name: string): string {
  const art = fuseArt(name);
  return (art && t().fuseNames[art.slug]) || name;
}
