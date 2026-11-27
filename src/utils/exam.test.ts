import { test } from 'node:test';
import assert from 'node:assert/strict';
import { examFacts, examStatusText, formatExamDuration, formatScore } from './exam.ts';

test('时长按分钟与小时写', () => {
  assert.equal(formatExamDuration(null), '');
  assert.equal(formatExamDuration(2400), '40 分钟');
  assert.equal(formatExamDuration(7200), '2 小时');
  assert.equal(formatExamDuration(9900), '2 小时 45 分');
});

test('分数去掉多余小数', () => {
  assert.equal(formatScore(12), '12');
  assert.equal(formatScore(12.5), '12.5');
  assert.equal(formatScore(1 / 3), '0.33');
});

test('摘要与状态', () => {
  assert.equal(examFacts({ sectionCount: 0, itemCount: 0, totalScore: 0, timeLimitSec: null }), '还没有结构');
  assert.equal(examFacts({ sectionCount: 3, itemCount: 40, totalScore: 100, timeLimitSec: 7200 }), '3 个部分 · 40 题 · 总分 100 · 2 小时');
  assert.equal(examStatusText({ status: 'ready', pendingGroups: 0, sectionCount: 3 }), '可以考');
  assert.equal(examStatusText({ status: 'draft', pendingGroups: 2, sectionCount: 3 }), '还有 2 组没出题');
  assert.equal(examStatusText({ status: 'draft', pendingGroups: 0, sectionCount: 0 }), '待规划');
});
