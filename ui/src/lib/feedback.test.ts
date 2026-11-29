import { describe, expect, it } from 'vitest';
import { canSend, escapeCloses, submit } from './feedback';
import { en } from './i18n/en';

const { feedbackTitle: TITLE, feedbackLead: LEAD, feedbackAttached: ATTACHED, feedbackNever: NEVER, send: SEND, cancel: CANCEL, sent: SENT, reportBug: OPEN } = en;
const stripText = en.somethingWrong;
const prefillFor = en.appSaid;
import strip from '../components/TroubleStrip.svelte?raw';

describe('trouble strip', () => {
  it('NUDGE-prefill: the strip names the reason and the dialog opens with it, ready to send', () => {
    const reason = "can't read the game log";
    expect(stripText(reason)).toBe("Something looks wrong: can't read the game log.");
    expect(prefillFor(reason)).toBe("The app said: can't read the game log.");
    expect(canSend(prefillFor(reason), false)).toBe(true);
  });

  it('NUDGE-prefill: Escape closes an empty box or the untouched prefill, never added words', () => {
    const prefill = prefillFor('x');
    expect(escapeCloses('', '')).toBe(true);
    expect(escapeCloses(prefill, prefill)).toBe(true);
    expect(escapeCloses(`${prefill} it froze`, prefill)).toBe(false);
    expect(escapeCloses('it froze', '')).toBe(false);
  });

  it('NUDGE-nosend: the strip never sends a report itself', () => {
    expect(strip).not.toMatch(/sendFeedback|send_feedback|invoke/);
  });
});

describe('feedback dialog', () => {
  it('FB-dialog: Send is off with an empty message', () => {
    expect(canSend('', false)).toBe(false);
    expect(canSend('   ', false)).toBe(false);
  });

  it('FB-dialog: Send is off while a send runs, and on for a message', () => {
    expect(canSend('it crashed', true)).toBe(false);
    expect(canSend('it crashed', false)).toBe(true);
    expect(canSend('é'.repeat(4000), false)).toBe(true);
    expect(canSend('é'.repeat(4001), false)).toBe(false);
  });

  it('BUG-words: says the agreed words', () => {
    expect(TITLE).toBe('Report a bug');
    expect(LEAD).toBe(
      "Tell me what went wrong. Your report goes to the developer with these files, so I can see what the app saw:",
    );
    expect(ATTACHED).toEqual([
      'what you wrote',
      "the app's log (game ids and states, no names)",
      'a summary of your journal: counts and states, no names',
      'app version and Windows version',
    ]);
    expect(NEVER).toBe('Your journal itself never leaves this PC.');
    expect([SEND, CANCEL, SENT, OPEN]).toEqual(['Send', 'Cancel', 'Sent. Thanks!', 'Report a bug']);
    const all = [TITLE, LEAD, NEVER, ...ATTACHED].join(' ').toLowerCase();
    for (const word of ['official', 'approved', 'safe', 'riot api']) expect(all).not.toContain(word);
  });

  it('FB-result: a sent report is ok; a failure keeps the app text', async () => {
    let got = '';
    expect(await submit(async (m) => void (got = m), '  hi  ')).toEqual({ ok: true });
    expect(got).toBe('hi');
    const failed = await submit(async () => {
      throw { kind: 'noConnection', detail: null };
    }, 'hi');
    expect(failed).toEqual({ ok: false, text: "Couldn't send: no connection" });
    const server = await submit(async () => {
      throw { kind: 'server', detail: '503' };
    }, 'hi');
    expect(server).toEqual({ ok: false, text: "Couldn't send: the server said 503" });
    expect(await submit(async () => { throw 'gone'; }, 'hi')).toEqual({ ok: false, text: "Couldn't send: the app did not answer" });
  });
});
