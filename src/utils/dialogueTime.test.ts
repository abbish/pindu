import { test } from 'node:test';
import assert from 'node:assert/strict';
import { activeStep, IDLE_MS, MAX_STEP_MS, RUNNING_IDLE_MS } from './dialogueTime.ts';

test('有效时长：在练才算，离开、发呆、休眠醒来不算', () => {
  const t = 1_000_000;
  // 刚操作过：这一段都算
  assert.equal(activeStep(t, t + 10_000, t + 5_000, false, true), 10_000);
  // 页面不可见：不算
  assert.equal(activeStep(t, t + 10_000, t + 5_000, false, false), 0);
  // 很久没操作、老师也没在回答：不算
  assert.equal(activeStep(t, t + 10_000, t - IDLE_MS, false, true), 0);
  // 很久没操作但老师正在回答（在看老师说话）：算
  assert.equal(activeStep(t, t + 10_000, t - IDLE_MS, true, true), 10_000);
  // 电脑休眠一小时后醒来：最多算一步
  assert.equal(activeStep(t, t + 3_600_000, t + 3_600_000, false, true), MAX_STEP_MS);
  // 老师在回答，但学生很久很久没动静（模型卡住、朗读停住）：也不算
  assert.equal(activeStep(t, t + 10_000, t - RUNNING_IDLE_MS, true, true), 0);
  // 时间倒退：不算
  assert.equal(activeStep(t, t - 1, t, false, true), 0);
});
