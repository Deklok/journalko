import { describe, expect, it } from 'vitest';
import { ATTACHED, CANCEL, LEAD, NEVER, OPEN, SEND, SENT, TITLE, canSend, submit } from './feedback';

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

  it('FB-words: says the agreed words', () => {
    expect(TITLE).toBe('Send feedback');
    expect(LEAD).toBe(
      "Tell me what happened or what you'd like. Your message goes to the developer with these files, so I can see what the app saw:",
    );
    expect(ATTACHED).toEqual([
      'your message',
      "the app's log (game ids and states, no names)",
      'a summary of your journal: counts and states, no names',
      'app version and Windows version',
    ]);
    expect(NEVER).toBe('Your journal itself never leaves this PC.');
    expect([SEND, CANCEL, SENT, OPEN]).toEqual(['Send', 'Cancel', 'Sent. Thanks!', 'Feedback']);
    const all = [TITLE, LEAD, NEVER, ...ATTACHED].join(' ').toLowerCase();
    for (const word of ['official', 'approved', 'safe', 'riot api']) expect(all).not.toContain(word);
  });

  it('FB-result: a sent report is ok; a failure keeps the app text', async () => {
    let got = '';
    expect(await submit(async (m) => void (got = m), '  hi  ')).toEqual({ ok: true });
    expect(got).toBe('hi');
    const failed = await submit(async () => {
      throw "Couldn't send: no connection";
    }, 'hi');
    expect(failed).toEqual({ ok: false, text: "Couldn't send: no connection" });
  });
});
