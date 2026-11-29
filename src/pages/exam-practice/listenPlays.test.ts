import { test } from 'node:test';
import assert from 'node:assert/strict';
import { committedListenPlays, mergeListenPlays, parseListenPlays, sanitizeListenPlays } from './listenPlays.ts';

test('parseListenPlays 只留正整数编号与非负遍数', () => {
  assert.deepEqual(parseListenPlays('{"12":2,"7":0}'), { 12: 2, 7: 0 });
  assert.deepEqual(parseListenPlays('{"a":1,"-3":1,"5":-1,"6":"2","8":1.7}'), { 8: 1 });
  assert.deepEqual(parseListenPlays('[1,2]'), {});
  assert.deepEqual(parseListenPlays('not json'), {});
  assert.deepEqual(parseListenPlays('null'), {});
  assert.deepEqual(sanitizeListenPlays(undefined), {});
});

test('mergeListenPlays 每篇取较大的', () => {
  assert.deepEqual(mergeListenPlays({ 1: 2, 2: 1 }, { 1: 1, 2: 3, 4: 1 }), { 1: 2, 2: 3, 4: 1 });
  assert.deepEqual(mergeListenPlays({}, {}), {});
});

test('committedListenPlays 去掉还没确认播出来的那一遍', () => {
  assert.deepEqual(committedListenPlays({ 1: 2, 2: 1, 3: 0 }, { 2: 1 }), { 1: 2 });
  assert.deepEqual(committedListenPlays({ 1: 1 }, {}), { 1: 1 });
});
