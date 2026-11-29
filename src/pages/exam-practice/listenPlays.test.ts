import { test } from 'node:test';
import assert from 'node:assert/strict';
import { parseListenPlays } from './listenPlays.ts';

test('parseListenPlays 只留正整数编号与非负遍数', () => {
  assert.deepEqual(parseListenPlays('{"12":2,"7":0}'), { 12: 2, 7: 0 });
  assert.deepEqual(parseListenPlays('{"a":1,"-3":1,"5":-1,"6":"2","8":1.7}'), { 8: 1 });
  assert.deepEqual(parseListenPlays('[1,2]'), {});
  assert.deepEqual(parseListenPlays('not json'), {});
  assert.deepEqual(parseListenPlays('null'), {});
});
