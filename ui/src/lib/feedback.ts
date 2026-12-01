import { t } from './i18n/lang.svelte';

// The same bound as the app's: longer messages are refused there.
export const MESSAGE_MAX = 4000;

export function escapeCloses(message: string, prefill: string): boolean {
  const text = message.trim();
  return text === '' || text === prefill.trim();
}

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

export async function submit(send: (message: string) => Promise<void>, message: string): Promise<SendResult> {
  try {
    await send(message.trim());
    return { ok: true };
  } catch (e) {
    return { ok: false, text: isFeedbackError(e) ? errorText(e) : t().sendNoAnswer };
  }
}
