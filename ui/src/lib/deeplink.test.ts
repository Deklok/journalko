import { describe, expect, it } from 'vitest';
import { parseDeepLink } from './deeplink';

describe('parseDeepLink', () => {
  it('gives null for an empty hash', () => expect(parseDeepLink('')).toBeNull());
  it('reads a set id, scope 0', () => expect(parseDeepLink('#set=abc')).toEqual({ seriesId: 'abc', scope: 0 }));
  it('reads a scope', () =>
    expect(parseDeepLink('#set=abc&scope=3')).toEqual({ seriesId: 'abc', scope: 3 }));
  it('falls back to scope 0 when the scope is not a number', () =>
    expect(parseDeepLink('#set=abc&scope=x')).toEqual({ seriesId: 'abc', scope: 0 }));
  it('gives null for a scope alone', () => expect(parseDeepLink('#scope=3')).toBeNull());
  it('gives null for an empty set id', () => expect(parseDeepLink('#set=')).toBeNull());
  it('decodes a URL-encoded id', () =>
    expect(parseDeepLink('#set=a%2Fb%20c')).toEqual({ seriesId: 'a/b c', scope: 0 }));
});
