import { describe, expect, it } from 'vitest';
import { en } from '../lib/i18n/en';
import { es } from '../lib/i18n/es';
import page from './privacy.html?raw';

// The main text of one language.
const main = (lang: string) => new RegExp(`<main lang="${lang}">([^]*?)</main>`).exec(page)![1];

describe('WEB-privacy: the privacy page', () => {
  it('WEB-privacy: has both notices, word for word as About has them, in both languages', () => {
    for (const notice of en.aboutNotices) expect(main('en')).toContain(`<p>${notice.text}</p>`);
    for (const notice of es.aboutNotices) {
      expect(main('es')).toContain(`<p>${notice.text}</p>`);
      expect(main('es')).toContain(`<p lang="en">${notice.original}</p>`);
    }
  });

  it('WEB-privacy: says the same things in both languages', () => {
    const parts = (lang: string) => main(lang).match(/<(h1|h2|h3|li|p)( class="\w+")?>/g);
    expect(parts('es')).toEqual(parts('en'));
    expect(main('en').match(/<h[23]>.*?<\/h[23]>/g)).toEqual([
      '<h2>The Windows app</h2>', '<h2>The web version</h2>', '<h3>Who can see it</h3>', '<h3>How to delete it</h3>',
      '<h2>Cookies</h2>', '<h2>Where your data is</h2>', '<h2>Contact</h2>',
    ]);
  });

  it('LINK-shown: says what a linked Windows app sends, and what the web keeps of it', () => {
    const lists = (lang: string) => [...main(lang).matchAll(/<ul>([^]*?)<\/ul>/g)].map((m) => m[1].trim().split(/\n\s*/).filter((line) => /If you link|Si (la )?vinculas|if you link|si vinculas/.test(line)));
    expect(lists('en').flat()).toEqual([
      "<li>If you link it to your web account, it sends which games make up each of your sets, when they ended, your training sessions (when, how long, characters and fuse), this PC's name, your main team and, if you connected it, your start.gg profile with the sets you said don't match. It gets the games your account has and this PC doesn't, with your rivals' names, so both show the same stats. You can unlink it any time, and the app then deletes those games from the PC.</li>",
      '<li>If you link the Windows app: your sets as it saw them and the names of your linked PCs. Those sets also fix how the same games are grouped for your opponents here.</li>',
      '<li>Your training sessions, if you link the Windows app. Only you can see them.</li>',
    ]);
    expect(lists('es').flat()).toEqual([
      '<li>Si la vinculas con tu cuenta web, envía qué partidas forman cada uno de tus sets, cuándo terminaron, tus sesiones de lab (cuándo, cuánto duraron, personajes y fuse), el nombre de esta PC, tu equipo main y, si lo conectaste, tu perfil de start.gg con los sets que dijiste que no coinciden. Recibe las partidas que tu cuenta tiene y esta PC no, con los nombres de tus rivales, para que las dos muestren las mismas estadísticas. Puedes desvincularla cuando quieras, y entonces la app borra esas partidas de la PC.</li>',
      '<li>Si vinculas la app de Windows: tus sets como ella los vio y los nombres de tus PCs vinculadas. Esos sets también corrigen cómo se agrupan las mismas partidas para tus rivales aquí.</li>',
      '<li>Tus sesiones de lab, si vinculas la app de Windows. Solo tú puedes verlas.</li>',
    ]);
  });

  it('ONE-text: says that the web keeps the main team', () => {
    expect(main('en')).toContain('<li>Your main team, if you pick one or your linked app has one.</li>');
    expect(main('es')).toContain('<li>Tu equipo main, si eliges uno o tu app vinculada tiene uno.</li>');
  });

  it('SGG-leave: says what connecting start.gg keeps, who sees it, and that Disconnect deletes it', () => {
    expect(main('en')).toContain("<li>If you connect start.gg, here or in a linked Windows app: a link to your profile there and, for each set it matches, the tournament and its picture's address, the round, your placement, the number of entrants and the bracket's link, and the ones you said don't match. Only you can see them, and Disconnect deletes them. The Tournaments tab loads those pictures from start.gg, which can see your IP address.</li>");
    expect(main('es')).toContain('<li>Si conectas start.gg, aquí o en una app de Windows vinculada: el link de tu perfil y, de cada set que coincide, el torneo y la dirección de su imagen, la ronda, tu lugar, el número de participantes y el link del bracket, y los que dijiste que no coinciden. Solo tú puedes verlos, y Desconectar los borra. La pestaña Torneos carga esas imágenes desde start.gg, que puede ver tu dirección IP.</li>');
  });

  it('TOUR-texts: says that start.gg can see the address of whoever opens Tournaments, for the app and for the web', () => {
    for (const [lang, app, web, whose] of [
      ['en', "The Tournaments tab loads each tournament's picture from start.gg, which can see your IP address.", 'The Tournaments tab loads those pictures from start.gg, which can see your IP address.', 'start.gg can see it too when you open the Tournaments tab.'],
      ['es', 'La pestaña Torneos carga la imagen de cada torneo desde start.gg, que puede ver tu dirección IP.', 'La pestaña Torneos carga esas imágenes desde start.gg, que puede ver tu dirección IP.', 'start.gg también puede verla cuando abres la pestaña Torneos.'],
    ]) {
      const [, windows, site] = main(lang).split('<h2>');
      expect(windows, `TOUR-texts: the app, ${lang}`).toContain(app);
      expect(site, `TOUR-texts: the web, ${lang}`).toContain(web);
      expect(main(lang), `TOUR-texts: where the data is, ${lang}`).toContain(whose);
    }
  });

  it('NAME-all: says where a name can show without sharing, and how to have it removed', () => {
    const seen = (lang: string) => main(lang).match(/<h3>[^<]*<\/h3>/g)![0];
    const part = (lang: string) => main(lang).split(seen(lang))[1].split('<h3>')[0];
    expect(part('en')).toMatch(/your stats also show on sets with you[^]*even if you never signed up[^]*stats from that set stay hidden[^]*write to me and I'll remove it\. If you're connected, that also disconnects you/);
    expect(part('es')).toMatch(/tus stats también salen en los sets contigo[^]*aunque nunca te hayas registrado[^]*stats de ese set no se muestran[^]*escríbeme y lo borro\. Si estás conectado, eso también te desconecta/);
  });

  it('WEB-privacy: the logo leads back to what opened it, also through the terms; otherwise to the front page', () => {
    const script = page.slice(page.indexOf('<body>')).match(/<script>([^]*?)<\/script>/)![1];
    // One visit: the pages of one tab, each opened from the one before.
    const logoAfter = (opened: string[], storage = true) => {
      const kept = new Map<string, string>();
      const refuse = () => {
        throw new Error('storage refused');
      };
      const sessionStorage = storage
        ? { getItem: (key: string) => kept.get(key) ?? null, setItem: (key: string, value: string) => void kept.set(key, value) }
        : { getItem: refuse, setItem: refuse };
      const logo = { href: '' };
      for (const referrer of opened) {
        const document = { referrer, querySelector: () => logo, querySelectorAll: () => [] };
        new Function('document', 'location', 'sessionStorage', script)(document, { origin: 'https://journalko.com' }, sessionStorage);
      }
      return logo.href;
    };
    const site = 'https://journalko.com';
    expect(logoAfter([`${site}/demo/`])).toBe('/demo/');
    expect(logoAfter([`${site}/app/`])).toBe('/app/');
    expect(logoAfter([`${site}/u/Ana-LAN`])).toBe('/app/');
    for (const elsewhere of ['', `${site}/`, 'https://journalko.pages.dev/', 'https://journalko.com.example/demo/']) expect(logoAfter([elsewhere])).toBe('/');
    expect(logoAfter([`${site}/demo/`, `${site}/terms`, `${site}/privacy`])).toBe('/demo/');
    expect(logoAfter([`${site}/demo/`, `${site}/`, `${site}/privacy`])).toBe('/');
    expect(logoAfter([`${site}/demo/`], false)).toBe('/demo/');
    expect(logoAfter([`${site}/demo/`, `${site}/terms`], false)).toBe('/');
  });

  it('WEB-privacy: can be read signed out: nothing it loads is behind the login', () => {
    const loads = [...page.matchAll(/(?:src|url)(?:=|\()['"]([^'"]+)/g)].map((m) => m[1]);
    expect(loads).toEqual(['/fonts/BarlowCondensed-BoldItalic.ttf']);
  });
});
