import { test } from 'node:test';
import assert from 'node:assert/strict';
import { daysBetween, daysText, methodLine, planDays, reviewTail, spreadText } from './planMethod.ts';

test('计划天数：记了就用，旧计划按起止日期算', () => {
  assert.equal(planDays({ study_period_days: 21 }), 21);
  assert.equal(planDays({ study_period_days: 0, start_date: '2026-10-18', end_date: '2026-10-31' }), 14);
  assert.equal(planDays({}), 0);
});

test('天数与复习尾巴按练习方法说', () => {
  assert.equal(daysText('thorough', 30), '1 个月');
  assert.equal(daysText('sprint', 1), '一天学完');
  assert.equal(daysText('standard', 14), '14 天');
  assert.deepEqual([reviewTail('sprint', 5), reviewTail('thorough', 30), reviewTail('standard', 14)], [0, 11, 3]);
  assert.equal(methodLine('standard', 14), '标准 · 14 天');
});

test('做题与朗读的分法', () => {
  assert.equal(spreadText(3, 1), '每天 3 项');
  assert.equal(spreadText(1, 1), '每天一项');
  assert.equal(spreadText(1, 2), '每 2 天一项');
});

test('日期范围的天数（含首尾）', () => {
  assert.equal(daysBetween('2026-10-18', '2026-10-31'), 14);
  assert.equal(daysBetween('2026-10-18', '2026-10-18'), 1);
  assert.equal(daysBetween('2026-10-18', '2026-10-17'), 0);
});
