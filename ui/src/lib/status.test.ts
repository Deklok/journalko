import { describe, expect, it } from 'vitest';
import { statusDot } from './status';

describe('I18N-kinds: the top bar status dot', () => {
  it('I18N-kinds: busy dot in Spanish', () => {
    const shell = { status: 'Partida en curso', statusKind: 'gameRunning' } as const;
    expect(statusDot(shell), 'busy dot in Spanish').toBe('busy');
    expect(statusDot({ status: 'Bajando resultados', statusKind: 'fetching' } as const)).toBe('busy');
    expect(statusDot({ status: 'Problema: io error', statusKind: 'problem' } as const)).toBe('problem');
    expect(statusDot({ status: 'Esperando', statusKind: 'watching' } as const)).toBeNull();
    expect(statusDot(null)).toBeNull();
  });
});
