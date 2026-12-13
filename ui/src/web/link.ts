// Linking a PC: the Windows app opens this site with a question in the address, and a Yes carries a code back to the
// app on the same PC. The app's half is crates/app/src/handover.rs.

// `proof` shows the app that the answer is to its own question, and ties the code to it.
export type Question = { port: number; proof: string; untilMs: number };
// `linked`: the app sent them back, and how it went.
export type Arrival = { question: Question | null; linked: boolean | null };

// What the address they came with says. Anyone can make such an address, so whatever isn't exactly what the app
// writes asks nothing. The demo has no app to answer.
export function arrivalOf(search: string, mode: string = import.meta.env.MODE): Arrival {
  const said = new URLSearchParams(mode === 'demo' ? '' : search);
  const linked = said.get('linked');
  const [port, proof, until] = [said.get('port') ?? '', said.get('proof') ?? '', said.get('until') ?? ''];
  const right = /^\d{4,5}$/.test(port) && Number(port) >= 1024 && Number(port) <= 65535 && /^[0-9a-f]{64}$/.test(proof) && /^\d{1,15}$/.test(until);
  return {
    question: right ? { port: Number(port), proof, untilMs: Number(until) } : null,
    linked: linked === 'yes' || linked === 'no' ? linked === 'yes' : null,
  };
}

// They said yes. Whether the browser is on its way to the app.
export async function handOver(
  { port, proof }: Question,
  page: {
    code: (proof: string) => Promise<string>;
    // The question is still on screen.
    asked: () => boolean;
    // Takes the question out of the address, or Back would ask it again.
    settle: () => void;
    // In place of this page: the code must not stay in the history.
    go: (address: string) => void;
  },
): Promise<boolean> {
  let code: string;
  try {
    code = await page.code(proof);
  } catch {
    // The strip says why, and the question is still there.
    return false;
  }
  if (!page.asked()) return false;
  page.settle();
  // This PC by its number: a name could lead elsewhere.
  page.go(`http://127.0.0.1:${port}/?code=${encodeURIComponent(code)}&proof=${proof}`);
  return true;
}
