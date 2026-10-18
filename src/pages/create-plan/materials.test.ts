import { test } from 'node:test';
import assert from 'node:assert/strict';
import { adjustDraft, practicesOfPlan, type Material } from './materials.ts';
import type { PlanPassageDraft } from '../../components/PlanPassagePicker/PlanPassagePicker.tsx';

const material: Material = {
  key: 'p1', kind: 'passage', id: 1, title: 'P', wordCount: 5,
  sets: [{ id: 11, mode: 'reading', name: '阅读', questionCount: 5, createdAt: '' }] as Material['sets'],
  carrierId: null, level: 'a2', textWords: 100, overlap: 0, description: '', tags: [],
};
const draft: PlanPassageDraft = { passageId: 1, title: 'P', level: 'a2', wordCount: 100, sets: material.sets, setIds: [11], doneSetIds: [] };

test('计划在练什么：单词、做题方式、朗读', () => {
  assert.deepEqual(practicesOfPlan(true, [{ setId: 11, mode: 'reading' }, { setId: null, mode: 'vocab', awaitingSet: true }, { setId: null, mode: 'reading' }]), ['words', 'reading', 'vocab', 'read']);
  assert.deepEqual(practicesOfPlan(false, []), []);
});

test('加上词汇理解：没题的等待出题；去掉阅读理解：没做的题去掉、做过的保留', () => {
  const added = adjustDraft(draft, material, ['reading'], ['reading', 'vocab']);
  assert.deepEqual([added.setIds, added.pendingModes], [[11], ['vocab']]);
  const removed = adjustDraft(added, material, ['reading', 'vocab'], ['vocab']);
  assert.deepEqual([removed.setIds, removed.pendingModes], [[], ['vocab']]);
  const done = adjustDraft({ ...draft, doneSetIds: [11] }, material, ['reading'], []);
  assert.deepEqual(done.setIds, [11]);
});
