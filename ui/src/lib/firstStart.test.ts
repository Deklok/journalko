import { describe, expect, it } from 'vitest';
import { dismissFirstStart } from './firstStart';
import { en } from './i18n/en';
import { es } from './i18n/es';

const { firstTitle: TITLE, gotIt: BUTTON, firstParagraphs: PARAGRAPHS } = en;

describe('first-start notice', () => {
  it('says the agreed words', () => {
    expect(TITLE).toBe('Before you start');
    expect(BUTTON).toBe('Got it');
    expect(PARAGRAPHS).toHaveLength(3);
    expect(PARAGRAPHS[0]).toContain("It isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games");
    expect(PARAGRAPHS[0]).toContain('You use it at your own risk.');
  });

  it('APP-words: paragraph 3 says when the app goes online and what a bug report carries', () => {
    expect(PARAGRAPHS[2]).toBe(
      "Your journal stays on this PC. The app goes online to ask Riot for your games and to look for a newer version. If you connect start.gg, it sends your profile link to journalko.com to get your tournament sets, and loads the tournaments' pictures from start.gg. If you send a bug report, the developer gets what you wrote, the app's log and a list of your sets, without player names.",
    );
    expect(es.firstParagraphs[2]).toBe(
      'Tu diario se queda en esta PC. La app se conecta a internet para pedirle a Riot tus partidas y para buscar una versión nueva. Si conectas start.gg, manda el link de tu perfil a journalko.com para traer tus sets de torneo, y carga las imágenes de los torneos desde start.gg. Si envías un reporte de error, al desarrollador le llega lo que escribiste, el log de la app y una lista de tus sets, sin nombres de jugadores.',
    );
  });

  it('NOTICE-retry: paragraph 2 says the retries in both languages', () => {
    expect(PARAGRAPHS[1]).toBe(
      "What it reads on this PC: the game's log, the player names in the game's last replay file, and the Riot Client's sign-in for your own account. With that sign-in it asks Riot's service for the summary of each online game you finish. If the summary isn't ready yet or the request fails, it asks again, at most 5 times for that game. It reads nothing else.",
    );
    expect(es.firstParagraphs[1]).toBe(
      'Lo que lee en esta PC: el log del juego, los nombres de jugadores del último replay del juego y la sesión del Riot Client de tu propia cuenta. Con esa sesión le pide al servicio de Riot el resumen de cada partida en línea que terminas. Si el resumen todavía no está listo o la petición falla, vuelve a pedirlo, 5 veces como máximo por partida. No lee nada más.',
    );
  });

  it('calls the dismiss function once and then goes away', async () => {
    let calls = 0;
    const gone = await dismissFirstStart(async () => void calls++);
    expect(calls).toBe(1);
    expect(gone).toBe(true);
  });

  it('goes away for this run even when the dismiss fails', async () => {
    let calls = 0;
    const gone = await dismissFirstStart(async () => {
      calls++;
      throw new Error('state.db is read-only');
    });
    expect(calls).toBe(1);
    expect(gone).toBe(true);
  });
});
