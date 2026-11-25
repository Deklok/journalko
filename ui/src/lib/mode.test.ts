import { describe, expect, it } from 'vitest';
import { modeKind } from './mode';

describe('modeKind', () => {
  it('knows private and casual lobbies', () => {
    expect(modeKind('Private')).toBe('private');
    expect(modeKind('Casual')).toBe('casual');
    expect(modeKind(' casual ')).toBe('casual');
  });

  it('gives no icon to anything else', () => {
    expect(modeKind('Ranked')).toBeNull();
    expect(modeKind('')).toBeNull();
    expect(modeKind(null)).toBeNull();
  });
});
