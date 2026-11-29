// When the Report a bug dialog's Send works, and how a failed send is worded. Its words are in `i18n`.
import { t } from './i18n/lang.svelte';

// The same bound as the app's: longer messages are refused there.
export const MESSAGE_MAX = 4000;

// Escape closes the dialog only while nothing the player wrote would be lost: an empty box, or
// one that still holds just the text it opened with.
export function escapeCloses(message: string, prefill: string): boolean {
  const text = message.trim();
  return text === '' || text === prefill.trim();
}

// Send is off while the message is empty (spaces count as empty) or a send is running.
export function canSend(message: string, sending: boolean): boolean {
  if (sending) return false;
  const text = message.trim();
  return text.length > 0 && [...text].length <= MESSAGE_MAX;
}

export type SendResult = { ok: true } | { ok: false; text: string };

// Why the app did not send a report; `detail` is the server's code for `server`.
export type FeedbackError = {
  kind: 'noConnection' | 'timeout' | 'tooMany' | 'server' | 'empty' | 'tooLong' | 'noTarget';
  detail: string | null;
};

function isFeedbackError(e: unknown): e is FeedbackError {
  return typeof e === 'object' && e !== null && typeof (e as FeedbackError).kind === 'string';
}

export function errorText(e: FeedbackError): string {
  const w = t();
  switch (e.kind) {
    case 'noConnection':
      return w.sendNoConnection;
    case 'timeout':
      return w.sendTimeout;
    case 'tooMany':
      return w.sendTooMany;
    case 'server':
      return w.sendServer(e.detail ?? '');
    case 'empty':
      return w.sendEmpty;
    case 'tooLong':
      return w.sendTooLong;
    case 'noTarget':
      return w.sendNoTarget;
  }
}

// Runs one send. A failure carries the app's kind, worded here.
export async function submit(send: (message: string) => Promise<void>, message: string): Promise<SendResult> {
  try {
    await send(message.trim());
    return { ok: true };
  } catch (e) {
    return { ok: false, text: isFeedbackError(e) ? errorText(e) : t().sendNoAnswer };
  }
}
