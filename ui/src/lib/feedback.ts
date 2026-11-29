// The words of the Send feedback dialog, and when its Send button works.
export const TITLE = 'Send feedback';
export const LEAD =
  "Tell me what happened or what you'd like. Your message goes to the developer with these files, so I can see what the app saw:";
export const ATTACHED = [
  'your message',
  "the app's log (game ids and states, no names)",
  'a summary of your journal: counts and states, no names',
  'app version and Windows version',
];
export const NEVER = 'Your journal itself never leaves this PC.';
export const SEND = 'Send';
export const SENDING = 'Sending…';
export const CANCEL = 'Cancel';
export const SENT = 'Sent. Thanks!';
// The top bar's button.
export const OPEN = 'Feedback';
// The same bound as the app's: longer messages are refused there.
export const MESSAGE_MAX = 4000;

// Send is off while the message is empty (spaces count as empty) or a send is running.
export function canSend(message: string, sending: boolean): boolean {
  if (sending) return false;
  const text = message.trim();
  return text.length > 0 && [...text].length <= MESSAGE_MAX;
}

export type SendResult = { ok: true } | { ok: false; text: string };

// Runs one send. A failure carries the app's own text ("Couldn't send: …"), shown as it is.
export async function submit(send: (message: string) => Promise<void>, message: string): Promise<SendResult> {
  try {
    await send(message.trim());
    return { ok: true };
  } catch (e) {
    return { ok: false, text: typeof e === 'string' ? e : "Couldn't send: the app did not answer" };
  }
}
