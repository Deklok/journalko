import { describe, expect, it, vi } from 'vitest';
import { stepsOf } from './back';
import { arrivalOf, handOver, type Question } from './link';

const PROOF = '0123456789abcdef'.repeat(4);
const UNTIL = 1_800_000_600_000;
const asks = (change: object = {}) => `?${new URLSearchParams({ port: '51734', proof: PROOF, until: String(UNTIL), ...change })}`;
const QUESTION: Question = { port: 51734, proof: PROOF, untilMs: UNTIL };

describe('what the address asks', () => {
  it('ONE-wait: the app’s own address reads whole, as often as it is read', () => {
    expect([arrivalOf(asks()), arrivalOf(asks())]).toEqual(Array(2).fill({ question: QUESTION, linked: null }));
    expect(arrivalOf('')).toEqual({ question: null, linked: null });
  });

  it('ONE-carry: a port or a proof the app never writes asks nothing', () => {
    const wrong = [
      { port: '80' }, { port: '1023' }, { port: '65536' }, { port: '8e3' }, { port: ' 8080' }, { port: '51734@evil.example' }, { port: '' },
      { proof: PROOF.slice(1) }, { proof: `${PROOF}0` }, { proof: PROOF.toUpperCase() }, { proof: PROOF.replace('0', 'g') }, { proof: '' },
      { until: 'soon' }, { until: '' },
    ];
    for (const change of wrong) expect(arrivalOf(asks(change)).question, JSON.stringify(change)).toBeNull();
    for (const port of ['1024', '65535']) expect(arrivalOf(asks({ port })).question?.port).toBe(Number(port));
  });

  it('ONE-back: how it went, and nothing else that says so', () => {
    expect(['yes', 'no', 'maybe', ''].map((linked) => arrivalOf(`?linked=${linked}`).linked)).toEqual([true, false, null, null]);
  });
});

// The page: what it did, in order. Its address is the browser's own.
function page(code: () => Promise<string> = async () => 'K7QM2XPD') {
  const did: string[] = [];
  const at = { pathname: '/app/', search: asks(), hash: '' };
  const kept = (state: unknown, _: string, address?: string | URL | null) => Object.assign(at, { search: String(address).slice(at.pathname.length), state });
  const steps = stepsOf({ location: at, history: { scrollRestoration: 'auto', pushState: kept, replaceState: kept, go: () => {} }, addEventListener: () => {} }, 'run');
  let asked = true;
  return {
    did,
    at,
    leave: () => (asked = false),
    page: {
      code: vi.fn((proof: string) => {
        did.push(`code for ${proof}`);
        return code();
      }),
      asked: () => asked,
      settle: () => steps.settle('/app/'),
      go: (address: string) => void did.push(`from ${at.pathname}${at.search} to ${address}`),
    },
  };
}

describe('a Yes', () => {
  it('ONE-carry ONE-back: goes to this PC, the question gone from the address first', async () => {
    const p = page();
    expect(await handOver(QUESTION, p.page)).toBe(true);
    expect(p.did).toEqual([`code for ${PROOF}`, `from /app/ to http://127.0.0.1:51734/?code=K7QM2XPD&proof=${PROOF}`]);
    const odd = page(async () => 'a&proof=b#c');
    await handOver(QUESTION, odd.page);
    expect(odd.did[1]).toContain('/?code=a%26proof%3Db%23c&proof=0123');
  });

  it('ONE-fail: without a code it goes nowhere, and the question stays', async () => {
    const p = page(async () => {
      throw new Error('unreachable');
    });
    expect(await handOver(QUESTION, p.page)).toBe(false);
    expect(p.did).toEqual([`code for ${PROOF}`]);
    expect(p.at.search).toBe(asks());
  });

  it('ONE-no: one who left the question while the code came is not linked', async () => {
    const p = page(async () => {
      p.leave();
      return 'K7QM2XPD';
    });
    expect(await handOver(QUESTION, p.page)).toBe(false);
    expect(p.did).toHaveLength(1);
  });
});
