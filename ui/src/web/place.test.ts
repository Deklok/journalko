import { describe, expect, it } from 'vitest';
import { addressOf, placeAt } from './place';

describe('PUB-search: where a shared profile is', () => {
  const CASES: [riotId: string, set: string | null, address: string][] = [
    ['Bo#LAN', null, '/u/Bo-LAN'],
    ['Bo#LAN', '1760000000000', '/u/Bo-LAN/s/1760000000000'],
    ['a-b-c#MX1', null, '/u/a-b-c-MX1'],
    ['El Niño 50%#ñ/1', null, '/u/El%20Ni%C3%B1o%2050%25-%C3%B1%2F1'],
  ];

  for (const [riotId, set, address] of CASES) {
    it(`PUB-search: ${riotId}${set ? ' and a set' : ''}, there and back`, () => {
      expect(addressOf('/', { riotId, set })).toBe(address);
      expect(placeAt('/', address)).toEqual({ riotId, set });
      const under = addressOf('/elsewhere/#', { riotId, set });
      expect(under).toBe(`/elsewhere/#${address.slice(1)}`);
      expect(placeAt('/elsewhere/#', under)).toEqual({ riotId, set });
    });
  }

  it('PUB-search: what follows the address is not part of it', () => {
    expect(placeAt('/', '/u/Bo-LAN?a=b')).toEqual({ riotId: 'Bo#LAN', set: null });
    expect(placeAt('/', '/u/Bo-LAN/')).toEqual({ riotId: 'Bo#LAN', set: null });
  });

  it('PUB-search: anywhere else is nobody’s', () => {
    for (const address of ['/app/', '/u/', '/u/Bo', '/u/-LAN', '/u/Bo-', '/u/Bo-LAN/x', '/u/Bo-LAN/s/', '/u/%zz-LAN']) {
      expect([address, placeAt('/', address)]).toEqual([address, null]);
    }
  });
});
