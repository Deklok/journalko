// What the first-start notice's button does. Its words are in `i18n`.

// Calls `dismiss` once. The notice goes away either way: a failed store only means it shows again on
// the next start, and a notice that cannot be closed would block the whole window.
export async function dismissFirstStart(dismiss: () => Promise<void>): Promise<boolean> {
  try {
    await dismiss();
  } catch {
    // Nothing was stored; the app side has logged why.
  }
  return true;
}
