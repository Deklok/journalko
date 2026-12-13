import { describe, expect, it } from 'vitest';
import { en } from '../lib/i18n/en';
import { es } from '../lib/i18n/es';
import privacy from './privacy.html?raw';
import page from './terms.html?raw';

const main = (lang: string, of = page) => new RegExp(`<main lang="${lang}">([^]*?)</main>`).exec(of)![1];
const CONTACT = '<!--email_off--><a href="mailto:support@journalko.com">support@journalko.com</a><!--/email_off-->';

describe('TERMS-words: the terms', () => {
  it('TERMS-words: the same sections in both languages', () => {
    const parts = (lang: string) => main(lang).match(/<(h1|h2|h3|li|p)( class="\w+")?>/g);
    expect(parts('es')).toEqual(parts('en'));
    expect(main('en').match(/<h2>.*?<\/h2>/g)).toEqual(
      ['The Windows app', 'The web version', 'Your games and your profile', 'No guarantees', 'Riot Games', 'Changes', 'Contact'].map((h) => `<h2>${h}</h2>`),
    );
  });

  it('TERMS-words: both notices, word for word as About has them; the Spanish keeps Riot’s English ones', () => {
    for (const notice of en.aboutNotices) expect(main('en')).toContain(`<p>${notice.text}</p>`);
    for (const notice of es.aboutNotices) {
      expect(main('es')).toContain(`<p>${notice.text}</p>`);
      expect(main('es')).toContain(`<p lang="en">${notice.original}</p>`);
    }
  });

  it('TERMS-words: requests go to the one address, in the marks that keep it readable without a script', () => {
    for (const of of [page, privacy]) {
      for (const lang of ['en', 'es']) expect(main(lang, of).split(CONTACT)).toHaveLength(2);
      expect([...of.matchAll(/[\w.]+@[\w.]+/g)].length).toBe(4);
    }
  });

  it('TERMS-words: the same day, look and manners as the privacy page', () => {
    const shared = (of: string) => [/<style>[^]*<\/style>/, /<p class="when">.*<\/p>/g, /<header>[^]*<\/header>/, /<footer>[^]*<\/footer>/, /<body>[^]*(<script>[^]*<\/script>)/].map((what) => {
      const found = of.match(what)!;
      return what.global ? [...found] : (found[1] ?? found[0]);
    });
    expect(shared(page)).toEqual(shared(privacy));
  });

  it('HOME-foot: both pages link privacy and terms', () => {
    for (const of of [page, privacy]) {
      const foot = /<footer>([^]*?)<\/footer>/.exec(of)![1];
      expect([...foot.matchAll(/href="([^"]+)"/g)].map((m) => m[1])).toEqual(['/privacy', '/terms', 'https://github.com/Deklok/journalko']);
    }
  });
});
