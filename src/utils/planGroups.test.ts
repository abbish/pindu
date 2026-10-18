import { test } from 'node:test';
import assert from 'node:assert/strict';
import { sectionOf, type PlanSectionInput } from './planGroups.ts';
import type { TodayStudySchedule } from '../types/study.ts';
import type { TodayPassageTask } from '../types/passage.ts';

const base: PlanSectionInput = { status: 'Active', startDate: '2026-10-10', preparing: false, passages: [], today: '2026-10-18' };
const schedule = (status: TodayStudySchedule['status']) => ({ status }) as TodayStudySchedule;
const task = (status: TodayPassageTask['status'], awaitingSet = false) => ({ status, awaitingSet }) as TodayPassageTask;

test('结束的、创建中的、暂停的先按状态分', () => {
  assert.equal(sectionOf({ ...base, status: 'Completed', preparing: true }), 'completed');
  assert.equal(sectionOf({ ...base, status: 'Terminated' }), 'terminated');
  assert.equal(sectionOf({ ...base, status: 'Pending', preparing: true }), 'preparing');
  assert.equal(sectionOf({ ...base, status: 'Paused' }), 'paused');
});

test('在学的按今天要做什么分', () => {
  assert.equal(sectionOf({ ...base, status: 'Pending', startDate: '2026-10-20' }), 'upcoming');
  assert.equal(sectionOf({ ...base, schedule: schedule('overdue') }), 'today');
  assert.equal(sectionOf({ ...base, schedule: schedule('completed'), passages: [task('due')] }), 'today');
  assert.equal(sectionOf({ ...base, schedule: schedule('completed'), passages: [task('completed')] }), 'doneToday');
  assert.equal(sectionOf({ ...base, passages: [task('due', true)] }), 'idle', '只剩等出题的：今天没有能做的');
  assert.equal(sectionOf(base), 'idle');
});
