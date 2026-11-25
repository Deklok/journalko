// Tells an async caller whether its answer is still wanted: only the newest start() is,
// and nothing is once stop() has been called (the component is gone).
export function latest() {
  let n = 0;
  return {
    start(): () => boolean {
      const mine = ++n;
      return () => mine === n;
    },
    stop() {
      n++;
    },
  };
}
