import { test } from 'node:test';
import assert from 'node:assert/strict';
import { badgeAmount, levelLeft, levelName, levelProgress, newFirst, nextTarget } from './badges.ts';
import type { Badge, BadgeId } from '../types/study.ts';

const HOUR = 3_600_000;
const b = (id: BadgeId, over: Partial<Badge> = {}): Badge => ({
  id, name: id, description: '', unit: '篇', current: 0, targets: [3, 10, 30, 60, 100], level: 0, levelDates: [null, null, null, null, null], isNew: false, ...over,
});

test('下一级与进度：从这一级的门槛算起', () => {
  assert.equal(nextTarget(b('reading')), 3);
  assert.equal(levelProgress(b('reading', { current: 2 })), 2 / 3);
  // 白银（10）到黄金（30）之间，读了 20 篇：一半
  assert.equal(levelProgress(b('reading', { current: 20, level: 2 })), 0.5);
  assert.equal(levelLeft(b('reading', { current: 7, level: 1 })), '3 篇');
  // 满级
  const full = b('reading', { current: 120, level: 5 });
  assert.equal(nextTarget(full), null);
  assert.equal(levelProgress(full), 1);
  assert.equal(levelLeft(full), null);
});

test('学习时长写成小时 / 分钟，不足一分钟也说 1 分钟', () => {
  const time = b('time', { unit: '小时', targets: [2 * HOUR, 8 * HOUR, 20 * HOUR, 40 * HOUR, 80 * HOUR] });
  assert.equal(badgeAmount(time, 90 * 60_000), '1.5 小时');
  assert.equal(levelLeft({ ...time, current: 2 * HOUR - 30_000 }), '1 分钟');
  assert.equal(levelLeft({ ...time, current: HOUR + 20 * 60_000 }), '40 分钟');
  assert.equal(badgeAmount(b('vocab', { unit: '个词' }), 1200), '1,200 个词');
});

test('级名与排序', () => {
  assert.equal(levelName(0), '还没点亮');
  assert.equal(levelName(1), '青铜');
  assert.equal(levelName(5), '钻石');
  assert.deepEqual(newFirst([b('habit'), b('vocab', { isNew: true }), b('time')]).map((x) => x.id), ['vocab', 'habit', 'time']);
});