import { expect, test } from 'vitest';
import { nameParts } from './names';

test('each name takes the id at its place', () => {
  expect(nameParts(['A', 'B'], ['a1', 'b2'])).toEqual([
    { name: 'A', id: 'a1' },
    { name: 'B', id: 'b2' },
  ]);
});

test('no ids means no links', () => {
  expect(nameParts(['A', 'B'], [])).toEqual([
    { name: 'A', id: null },
    { name: 'B', id: null },
  ]);
});

test('an empty id is not a link, and a short list leaves the rest plain', () => {
  expect(nameParts(['A', 'B'], [''])).toEqual([
    { name: 'A', id: null },
    { name: 'B', id: null },
  ]);
  expect(nameParts([], ['x'])).toEqual([]);
});
