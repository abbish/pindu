import { test } from 'node:test';
import assert from 'node:assert/strict';
import { answerText, dialogueMaterials, wordsSummary } from './todaySummary.ts';
import type { WordPracticeState } from '../types/study.ts';

const w = (wordId: number, stepResults: boolean[], extra: Partial<WordPracticeState> = {}) =>
  ({ wordId, stepResults, passed: stepResults.every(Boolean), wordInfo: { word: `w${wordId}` }, ...extra }) as unknown as WordPracticeState;

test('今天的单词：同一个词以最后一次为准；复习词只算第三步', () => {
  const s = wordsSummary([w(1, [false, true, true]), w(1, [true, true, true]), w(2, [false, false, true], { isReview: true, passed: true }), w(3, [true, false, true])]);
  assert.equal(s.total, 3);
  assert.equal(s.passed, 2);
  assert.equal(Math.round(s.stepAccuracy), Math.round((3 + 1 + 2) / 7 * 100));
  assert.deepEqual(s.difficultList.map((x) => x.wordId), [3]);
});

test('答案怎么显示', () => {
  assert.equal(answerText({ kind: 'choice', options: ['a', 'b'] }, '1'), 'B. b');
  assert.equal(answerText({ kind: 'true_false', options: [] }, 'false'), '错误');
  assert.equal(answerText({ kind: 'cloze', options: [] }, 'trash'), 'trash');
  assert.equal(answerText({ kind: 'choice', options: ['a'] }, ''), '没有作答');
});

test('dialogueMaterials：今天的短文在前、词汇本练习算词汇本、去重', () => {
  const list = dialogueMaterials(
    [
      { passageId: 1, title: 'Zoo', wordBookId: null },
      { passageId: 9, title: '动物', wordBookId: 3 },
      { passageId: 1, title: 'Zoo', wordBookId: null },
    ],
    [
      { id: 3, title: '动物' },
      { id: 4, title: '颜色' },
    ]
  );
  assert.deepEqual(list, [
    { kind: 'passage', refId: 1, label: '《Zoo》' },
    { kind: 'word_book', refId: 3, label: '词汇本《动物》' },
    { kind: 'word_book', refId: 4, label: '词汇本《颜色》' },
  ]);
});
