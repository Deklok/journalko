import { describe, expect, it } from 'vitest';
import { dismissFirstStart } from './firstStart';
import { en } from './i18n/en';

const { firstTitle: TITLE, gotIt: BUTTON, firstParagraphs: PARAGRAPHS } = en;

describe('first-start notice', () => {
  it('says the agreed words', () => {
    expect(TITLE).toBe('Before you start');
    expect(BUTTON).toBe('Got it');
    expect(PARAGRAPHS).toHaveLength(3);
    expect(PARAGRAPHS[0]).toContain("It isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games");
    expect(PARAGRAPHS[0]).toContain('You use it at your own risk.');
  });

  it('BUG-notice: the third paragraph names Report a bug as the one exception', () => {
    expect(PARAGRAPHS[2]).toBe(
      "Your journal stays on this PC. JournalKO sends it nowhere. It asks the internet whether a newer version of itself exists, and when you press Send in Report a bug, it sends what you wrote and its diagnostic files to the developer. Nothing else leaves.",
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
