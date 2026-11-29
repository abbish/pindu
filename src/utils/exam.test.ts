import { test } from 'node:test';
import assert from 'node:assert/strict';
import { examFacts, examStatusText, formatExamDuration, formatScore, hasOpenAttempt } from './exam.ts';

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
  assert.equal(examStatusText({ status: 'ready', pendingGroups: 0, sectionCount: 3, origin: 'generated' }), '已完成');
  assert.equal(examStatusText({ status: 'draft', pendingGroups: 2, sectionCount: 3, origin: 'generated' }), '2 组待出题');
  assert.equal(examStatusText({ status: 'draft', pendingGroups: 0, sectionCount: 0, origin: 'generated' }), '待规划');
  // 照原卷录入的试卷不说「出题」「规划」
  assert.equal(examStatusText({ status: 'draft', pendingGroups: 1, sectionCount: 3, origin: 'transcribed' }), '1 组待录入');
  assert.equal(examStatusText({ status: 'draft', pendingGroups: 0, sectionCount: 0, origin: 'transcribed' }), '录入中');
  assert.equal(examStatusText({ status: 'ready', pendingGroups: 0, sectionCount: 3, origin: 'transcribed' }), '已完成');
});

test('没交卷的作答只看同一个计划里的', () => {
  const list = [
    { status: 'graded' as const, planId: 3 },
    { status: 'in_progress' as const, planId: null },
  ];
  assert.equal(hasOpenAttempt(list, 3), false);
  assert.equal(hasOpenAttempt(list, null), true);
  assert.equal(hasOpenAttempt([...list, { status: 'in_progress' as const, planId: 3 }], 3), true);
  assert.equal(hasOpenAttempt([{ status: 'submitted' as const, planId: 3 }], 3), false);
});
