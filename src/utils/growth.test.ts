import { test } from 'node:test';
import assert from 'node:assert/strict';
import { axisLabel, axisTicks, GROWTH_METRIC_LABEL, hoursText, metricValue, nextMilestone, weekBars, weekDays, weekLabel } from './growth.ts';

test('里程碑：下一个、还差几个、从上一个算起的进度', () => {
  const milestones = [
    { count: 10, reachedDate: '2026-11-01' },
    { count: 20, reachedDate: '2026-11-10' },
    { count: 50, reachedDate: null },
    { count: 100, reachedDate: null },
  ];
  assert.deepEqual(nextMilestone({ known: 35, milestones }), { target: 50, left: 15, progress: 0.5 });
  assert.deepEqual(nextMilestone({ known: 0, milestones: [{ count: 10, reachedDate: null }] }), { target: 10, left: 10, progress: 0 });
  assert.equal(nextMilestone({ known: 10000, milestones: [{ count: 10000, reachedDate: '2026-11-01' }] }), null);


});

test('周柱子：按切换的项取累计与新增', () => {
  const weeks = [{ start: '2026-11-16', knownNew: 2, knownTotal: 5, wordsReadNew: 100, wordsReadTotal: 300, activeMsNew: 60000, activeMsTotal: 120000, passagesNew: 1 }];
  assert.deepEqual(weekBars(weeks, 'known'), [{ start: '2026-11-16', total: 5, added: 2 }]);
  // 学习时长在前、默认看它
  assert.deepEqual(Object.keys(GROWTH_METRIC_LABEL), ['time', 'known']);
  assert.deepEqual(weekBars(weeks, 'time'), [{ start: '2026-11-16', total: 120000, added: 60000 }]);
  assert.equal(weekLabel('2026-11-02'), '11/2');
  // 前面全空的周不画，但至少画 6 周
  const empty = { knownNew: 0, knownTotal: 0, wordsReadNew: 0, wordsReadTotal: 0, activeMsNew: 0, activeMsTotal: 0, passagesNew: 0 };
  const twelve = Array.from({ length: 12 }, (_, i) => ({ ...empty, start: `w${i}`, knownTotal: i >= 3 ? 1 : 0 }));
  assert.equal(weekBars(twelve, 'known')[0].start, 'w3');
  assert.equal(weekBars(twelve.map((w, i) => ({ ...w, knownTotal: i === 11 ? 1 : 0 })), 'known').length, 6);
  assert.equal(weekBars(twelve.map((w) => ({ ...w, knownTotal: 0 })), 'known').length, 6);
});

test('数值与时长写法', () => {
  assert.equal(metricValue('known', 12480), '12,480');
  assert.equal(hoursText(40 * 60000), '40 分钟');
  assert.equal(hoursText(90 * 60000), '1.5 小时');
  assert.equal(hoursText(120 * 60000), '2 小时');
  assert.equal(metricValue('time', 0), '0 秒');
  assert.equal(hoursText(41_153), '41 秒');
});

test('本周七天', () => {
  // 2026-11-27 是周五
  assert.deepEqual(weekDays('2026-11-27'), ['2026-11-23', '2026-11-24', '2026-11-25', '2026-11-26', '2026-11-27', '2026-11-28', '2026-11-29']);
  assert.equal(weekDays('2026-11-23')[0], '2026-11-23');
});

test('纵轴刻度：有下限，放得下最大值，步长取好看的数', () => {
  const min = 60_000;
  // 只学了 2 分钟：轴到 30 分钟，柱子不顶满
  assert.deepEqual(axisTicks('time', 2 * min), [0, 10 * min, 20 * min, 30 * min]);
  assert.deepEqual(axisTicks('time', 0), [0, 10 * min, 20 * min, 30 * min]);
  // 100 分钟 → 每格 60 分钟
  assert.deepEqual(axisTicks('time', 100 * min), [0, 60 * min, 120 * min, 180 * min]);
  assert.deepEqual(axisTicks('known', 3), [0, 10, 20, 30]);
  assert.deepEqual(axisTicks('known', 160), [0, 100, 200, 300]);
  // 超过最大步长时按它的倍数
  assert.deepEqual(axisTicks('known', 100_000), [0, 40000, 80000, 120000]);
  assert.equal(axisLabel('time', 0), '0');
  assert.equal(axisLabel('time', 30 * min), '30 分钟');
  assert.equal(axisLabel('time', 90 * min), '1.5 小时');
});
