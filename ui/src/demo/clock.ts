// The demo's games read the same wherever it is opened: every time in them, and its clock, move by the viewer's
// offset from UTC, so a set played at 16:30 UTC shows at 16:30, and its days are the file's days.

// Minutes behind UTC at `ms`, as `Date#getTimezoneOffset` counts them.
export type Offset = (ms: number) => number;

const here: Offset = (ms) => new Date(ms).getTimezoneOffset();

// The offset is the one at the moved time, which differs near a daylight-saving change.
export function moved(ms: number, offset: Offset = here): number {
  return ms + offset(ms + offset(ms) * 60_000) * 60_000;
}

// For `JSON.parse`: every `…Ms` number of the file is a time.
export function revive(offset: Offset = here) {
  return (key: string, value: unknown) => (key.endsWith('Ms') && typeof value === 'number' ? moved(value, offset) : value);
}

// From here on `Date.now()` and `new Date()` start at `nowMs` and run on. Set before anything reads the time.
export function setClock(nowMs: number, real: DateConstructor = Date): void {
  const since = real.now();
  const now = () => nowMs + real.now() - since;
  class DemoDate extends real {
    constructor(...given: unknown[]) {
      // @ts-expect-error: whatever Date itself takes.
      super(...(given.length === 0 ? [now()] : given));
    }
    static now() {
      return now();
    }
  }
  globalThis.Date = DemoDate as DateConstructor;
}
