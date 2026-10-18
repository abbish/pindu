import { test } from 'node:test';
import assert from 'node:assert/strict';
import { dictationOrder } from './wordDictation.ts';

test('听写顺序：不打乱时保持原顺序，打乱时元素不变、不改原数组', () => {
  const items = [1, 2, 3, 4, 5];
  assert.deepEqual(dictationOrder(items, false), items);
  const shuffled = dictationOrder(items, true, () => 0);
  assert.deepEqual([...shuffled].sort(), items);
  assert.notDeepEqual(shuffled, items);
  assert.deepEqual(items, [1, 2, 3, 4, 5]);
});
