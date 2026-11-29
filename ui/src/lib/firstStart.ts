// The words of the first-start notice, and what its button does.
export const TITLE = 'Before you start';
export const BUTTON = 'Got it';
export const PARAGRAPHS = [
  "JournalKO is a fan project. It isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. You use it at your own risk.",
  "What it reads on this PC: the game's log, the player names in the game's last replay file, and the Riot Client's sign-in for your own account. With that sign-in it asks Riot's service for the summary of each online game you finish, once per game. It reads nothing else.",
  "Your journal stays on this PC. JournalKO sends it nowhere. It asks the internet whether a newer version of itself exists, and when you press Send in Report a bug, it sends what you wrote and its diagnostic files to the developer. Nothing else leaves.",
];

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
