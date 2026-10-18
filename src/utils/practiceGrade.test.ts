import { test } from 'node:test';
import assert from 'node:assert/strict';
import { attemptPercent, gradeOf } from './practiceGrade.ts';

test('等级按正确率', () => {
  assert.deepEqual([100, 92, 85, 72, 25].map((p) => gradeOf(p).level), ['A+', 'A', 'B', 'C', 'D']);
});

test('做题的正确率：开放题评了分才算进去', () => {
  assert.equal(attemptPercent({ objectiveCorrect: 4, objectiveTotal: 16 }), 25);
  assert.equal(attemptPercent({ objectiveCorrect: 4, objectiveTotal: 4, openScore: 2, openTotal: 4 }), 75);
  assert.equal(attemptPercent({ objectiveCorrect: 4, objectiveTotal: 4, openScore: null, openTotal: 4 }), 100);
});
