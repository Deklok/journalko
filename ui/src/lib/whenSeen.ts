// Calls `then` once `end`, what closes a list, comes into view. For an effect: gives back what stops it.
export function whenSeen(end: Element | undefined, then: () => void): (() => void) | undefined {
  if (!end) return;
  const watcher = new IntersectionObserver((entries) => {
    if (entries.some((entry) => entry.isIntersecting)) then();
  });
  watcher.observe(end);
  return () => watcher.disconnect();
}
