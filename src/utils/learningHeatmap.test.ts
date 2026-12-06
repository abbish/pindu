import { test } from 'node:test';
import assert from 'node:assert/strict';
import { buildHeatmap, heatLevel, studyTimeText, toLocalDateKey } from './learningHeatmap.ts';

test('等级按最大值四等分，0 为无学习', () => {
  assert.equal(heatLevel(0, 20), 0);
  assert.equal(heatLevel(1, 20), 1);
  assert.equal(heatLevel(5, 20), 1);
  assert.equal(heatLevel(6, 20), 2);
  assert.equal(heatLevel(20, 20), 4);
  assert.equal(heatLevel(3, 0), 0);
});

test('网格：周一开头，最后一列含今天，之后为 future；深浅按学习时长', () => {
  const today = new Date(2026, 9, 7); // 2026-10-07 周三
  const grid = buildHeatmap(
    [
      { date: '2026-10-05', active_ms: 20 * 60000, practiced_words: 10, mastered_words: 4 },
      { date: '2026-10-07', active_ms: 9 * 60000, practiced_words: 5, mastered_words: 0 },
      { date: '2026-08-01', active_ms: 99 * 60000, practiced_words: 99, mastered_words: 9 }, // 区间外
    ],
    today,
    2
  );
  assert.equal(grid.weeks.length, 2);
  assert.equal(grid.weeks[0][0].date, '2026-09-28'); // 第一列周一
  const last = grid.weeks[1];
  assert.equal(last[0].date, '2026-10-05');
  assert.equal(last[0].level, 4);
  assert.equal(last[2].isToday, true);
  assert.equal(last[2].level, 2);
  assert.equal(last[3].future, true);
  assert.equal(grid.activeDays, 2);
  assert.equal(grid.totalMs, 29 * 60000);
  assert.deepEqual(grid.monthLabels, [{ column: 0, label: '9月' }, { column: 1, label: '10月' }]);
});

test('回归：只做了对话练习、模拟考试或自由做题的日子也算学过', () => {
  const today = new Date(2026, 9, 7);
  const grid = buildHeatmap(
    [
      { date: '2026-10-05', active_ms: 30 * 60000, practiced_words: 0, mastered_words: 0, dialogues: 2 },
      { date: '2026-10-06', active_ms: 0, practiced_words: 0, mastered_words: 0, passages: 1 },
      { date: '2026-10-07', active_ms: 15 * 60000, practiced_words: 0, mastered_words: 0, exams: 1 },
    ],
    today,
    1
  );
  const [mon, tue, wed] = grid.weeks[0];
  assert.equal(mon.level, 4);
  assert.equal(mon.dialogues, 2);
  assert.equal(tue.level, 1, '学过但没有时长的至少最浅一级');
  assert.equal(wed.level, 2);
  assert.equal(wed.exams, 1);
  assert.equal(grid.activeDays, 3);
});

test('学习时长的说法', () => {
  assert.equal(studyTimeText(0), '0 分钟');
  assert.equal(studyTimeText(20000), '1 分钟');
  assert.equal(studyTimeText(25 * 60000), '25 分钟');
  assert.equal(studyTimeText(60 * 60000), '1 小时');
  assert.equal(studyTimeText(95 * 60000), '1 小时 35 分钟');
});

test('本地日期键', () => {
  assert.equal(toLocalDateKey(new Date(2026, 0, 5)), '2026-01-05');
});
