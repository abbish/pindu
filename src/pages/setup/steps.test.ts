import { test } from 'node:test';
import assert from 'node:assert/strict';
import { unfinishedSteps } from './steps.ts';
import type { SetupStatus } from '../../types/setup.ts';

const status = (over: Partial<SetupStatus> = {}): SetupStatus => ({
  ai: { ready: false, providerName: null, modelName: null },
  speechReady: false,
  localModels: { supported: true, dictation: false, pronunciation: false },
  learnerSet: false,
  record: { completedAt: null, dismissedAt: null, skipped: [] },
  ...over,
});

test('全新安装：AI、朗读、开口说都还没准备好', () => {
  assert.deepEqual(unfinishedSteps(status()), ['ai', 'speech', 'speak']);
});

test('都准备好了：没有剩下的', () => {
  const ready = status({
    ai: { ready: true, providerName: 'DeepSeek', modelName: 'DeepSeek Flash' },
    speechReady: true,
    localModels: { supported: true, dictation: true, pronunciation: true },
  });
  assert.deepEqual(unfinishedSteps(ready), []);
});

test('开口说要两个模型都下好；电脑跑不了本机模型时不算没准备好', () => {
  assert.deepEqual(unfinishedSteps(status({ localModels: { supported: true, dictation: true, pronunciation: false } })), ['ai', 'speech', 'speak']);
  assert.deepEqual(unfinishedSteps(status({ localModels: { supported: false, dictation: false, pronunciation: false } })), ['ai', 'speech']);
});
