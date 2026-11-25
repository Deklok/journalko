import type { StartupView } from './types';

// The first-run notice, only for a copy that can start with Windows and while the app asks for it.
export function showNotice(view: StartupView | null): boolean {
  return view !== null && view.available && view.notice;
}

// The notice's `Turn off`. The notice goes away only once the switch really is off; if turning it
// off failed, the answer still says on and the notice stays.
export async function turnOff(
  setStartup: (on: boolean) => Promise<StartupView>,
  dismiss: () => Promise<StartupView>,
): Promise<StartupView> {
  const view = await setStartup(false);
  return view.on ? view : dismiss();
}
