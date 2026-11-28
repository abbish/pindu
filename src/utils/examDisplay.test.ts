import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  answerText,
  attemptPercentText,
  attemptScoreText,
  attemptTrend,
  canTakePlanExam,
  examItemNumbers,
  groupHeading,
  groupScoreText,
  isDateNotBefore,
  isOpenPlanStatus,
  itemPromptText,
  noteText,
  optionLetter,
  parseMatchBank,
  sectionScoresText,
  sectionNote,
  showSkillBadge,
  wordLimitStated,
  selectOptions,
  splitList,
} from './examDisplay';
import type { ExamAttemptBrief, ExamItem, GroupParams } from '../types/exam';

const item = (content: ExamItem['content'], answer: ExamItem['answer']): ExamItem => ({ id: 1, content, answer, explanation: null });

test('选项字母', () => {
  assert.equal(optionLetter(0), 'A');
  assert.equal(optionLetter(3), 'D');
});

test('选择题：本题选项优先，没有就用题组共用的', () => {
  const shared: GroupParams = { prototype: 'select', options: ['True', 'False', 'Not Given'], multi: false, partial: false };
  const own = item({ prototype: 'select', stem: 'Q', options: ['cat', 'dog'] }, { prototype: 'select', correct: [1] });
  const none = item({ prototype: 'select', stem: 'Q', options: [] }, { prototype: 'select', correct: [2] });
  assert.deepEqual(selectOptions(shared, own), ['cat', 'dog']);
  assert.equal(answerText(shared, own), 'B. dog');
  assert.equal(answerText(shared, none), 'C. Not Given');
});

test('多选答案用分号隔开', () => {
  const p: GroupParams = { prototype: 'select', options: [], multi: true, partial: true };
  const it = item({ prototype: 'select', stem: 'Q', options: ['a', 'b', 'c'] }, { prototype: 'select', correct: [0, 2] });
  assert.equal(answerText(p, it), 'A. a；C. c');
});

test('匹配：答案带选项文字；找不到选项时只显示编号', () => {
  const p: GroupParams = { prototype: 'match', bank: [{ key: 'i', text: 'Causes' }], reuse: false };
  assert.equal(answerText(p, item({ prototype: 'match', prompt: 'Para A' }, { prototype: 'match', key: 'i' })), 'i. Causes');
  assert.equal(answerText(p, item({ prototype: 'match', prompt: 'Para B' }, { prototype: 'match', key: 'ii' })), 'ii');
});

test('填空：可接受的答案；题面没有句子时说第几空', () => {
  const p: GroupParams = { prototype: 'fill', layout: 'x [[3]]', bank: [], maxWords: 2 };
  const it = item({ prototype: 'fill', blank: 3, text: null }, { prototype: 'fill', accepted: ['bus', 'a bus'] });
  assert.equal(answerText(p, it), 'bus / a bus');
  assert.equal(itemPromptText(it), '第 3 空');
});

test('排序：按正确顺序排出片段', () => {
  const p: GroupParams = { prototype: 'order', partial: false };
  const it = item({ prototype: 'order', segments: ['b', 'c', 'a'] }, { prototype: 'order', order: [2, 0, 1] });
  assert.equal(answerText(p, it), 'a → b → c');
  assert.equal(itemPromptText(it), 'A. b  B. c  C. a');
});

test('写作 / 口语没有标准答案', () => {
  const p: GroupParams = { prototype: 'write', rubric: { criteria: [] }, minWords: 150, maxWords: null };
  assert.equal(answerText(p, item({ prototype: 'write', prompt: 'Write', reference: null }, { prototype: 'write' })), '');
});

test('题组分值：填空说空', () => {
  assert.equal(groupScoreText({ count: 10, points: 1, params: { prototype: 'fill', layout: null, bank: [], maxWords: null } }), '10 空 × 1 分');
  assert.equal(groupScoreText({ count: 2, points: 2.5, params: { prototype: 'order', partial: false } }), '2 题 × 2.5 分');
});

const attempt = (over: Partial<ExamAttemptBrief>): ExamAttemptBrief => ({
  id: 1,
  examId: 1,
  planId: null,
  status: 'graded',
  score: null,
  total: null,
  reported: null,
  sections: [],
  startedAt: '2026-11-01T01:00:00.000Z',
  submittedAt: null,
  gradedAt: null,
  ...over,
});

test('成绩趋势：只算交了卷、有分数的，按时间排', () => {
  const list = [
    attempt({ id: 2, score: 30, total: 40, submittedAt: '2026-11-03T01:00:00.000Z' }),
    attempt({ id: 1, score: 20, total: 40, submittedAt: '2026-11-02T01:00:00.000Z' }),
    attempt({ id: 3, status: 'in_progress', score: null }),
    attempt({ id: 4, score: 10, total: 0 }),
    attempt({ id: 5, status: 'submitted', score: 1, total: 40, submittedAt: '2026-11-04T01:00:00.000Z' }),
  ];
  assert.deepEqual(attemptTrend(list).map((t) => [t.id, t.ratio]), [
    [1, 0.5],
    [2, 0.75],
  ]);
});

test('作答的分数文字：卷面得分 / 满分，评完才出分', () => {
  assert.equal(attemptScoreText(attempt({})), '—');
  // 卷面得分，和 AI 换算的参考分无关
  assert.equal(attemptScoreText(attempt({ status: 'graded', score: 8, total: 32, reported: { label: '总分', value: 40, max: 100, sections: [] } })), '8 / 32 分');
  assert.equal(attemptScoreText(attempt({ status: 'graded', score: 11.75, total: 21 })), '11.8 / 21 分');
  assert.equal(attemptScoreText(attempt({ status: 'graded', score: 3, total: 0 })), '—');
  // 写作 / 口语还在评：客观题的分数先不出
  assert.equal(attemptScoreText(attempt({ status: 'submitted', score: 3, total: 21 })), '评分中');
  assert.equal(attemptPercentText(attempt({ status: 'submitted', score: 3, total: 21 })), '—');
  assert.equal(attemptPercentText(attempt({ status: 'graded', score: 12, total: 21 })), '57%');
  assert.equal(
    sectionScoresText(attempt({ sections: [{ sectionId: 1, title: '听力', skill: 'listening', raw: 30, full: 40, converted: null }] })),
    '听力 30/40'
  );
});

test('计划里的考试能不能考', () => {
  assert.equal(canTakePlanExam({ planStatus: 'Active', examStatus: 'ready', status: 'due' }), true);
  assert.equal(canTakePlanExam({ planStatus: 'Pending', examStatus: 'ready', status: 'overdue' }), true);
  assert.equal(canTakePlanExam({ planStatus: 'Paused', examStatus: 'ready', status: 'due' }), false);
  assert.equal(canTakePlanExam({ planStatus: 'Active', examStatus: 'draft', status: 'due' }), false);
  assert.equal(canTakePlanExam({ planStatus: 'Active', examStatus: 'ready', status: 'upcoming' }), false);
});

test('没结束的计划与日期校验', () => {
  assert.equal(isOpenPlanStatus('Paused'), true);
  assert.equal(isOpenPlanStatus('Completed'), false);
  assert.equal(isDateNotBefore('2026-11-27', '2026-11-27'), true);
  assert.equal(isDateNotBefore('2026-11-26', '2026-11-27'), false);
  assert.equal(isDateNotBefore('', '2026-11-27'), false);
});

test('试卷详情卷面的题号：原题号优先，没有的按整卷顺序', () => {
  const it = (id: number, label: string | null) => ({ id, source: { label } });
  const sections = [{ groups: [{ items: [it(1, '(5)'), it(2, null)] }] }, { groups: [{ items: [it(3, ' 1 ')] }] }];
  assert.deepEqual([...examItemNumbers(sections)], [
    [1, '(5)'],
    [2, '2'],
    [3, '1'],
  ]);
});

test('编辑题组：词库与选项列的写法', () => {
  assert.deepEqual(splitList(' linen / jewellery /  '), ['linen', 'jewellery']);
  assert.deepEqual(splitList('True\nFalse\nNot Given'), ['True', 'False', 'Not Given']);
  assert.deepEqual(parseMatchBank('A. Heading one\nii）Heading two\n\nC、Third'), [
    { key: 'A', text: 'Heading one' },
    { key: 'ii', text: 'Heading two' },
    { key: 'C', text: 'Third' },
  ]);
  assert.equal(parseMatchBank('Heading without key'), null);
  assert.equal(parseMatchBank('  '), null);
});
test('部分说明和某组说明一样时不重复显示', () => {
  const groups = [{ instructions: 'Choose the best answer.' }, { instructions: '' }];
  assert.equal(sectionNote({ instructions: ' Choose the best answer. ', groups }), '');
  assert.equal(sectionNote({ instructions: 'Read the text.', groups }), 'Read the text.');
  assert.equal(sectionNote({ instructions: null, groups }), '');
});
test('说明里 AI 留下的占位当作没有', () => {
  assert.equal(noteText('null'), '');
  assert.equal(noteText(' None '), '');
  assert.equal(noteText('无'), '');
  assert.equal(noteText('Read the text.'), 'Read the text.');
  assert.equal(sectionNote({ instructions: 'null', groups: [] }), '');
});
test('题组名称和部分标题一样时不再显示；带着部分标题的只留具体题型', () => {
  assert.equal(groupHeading('书面表达', '书面表达'), '');
  assert.equal(groupHeading('阅读理解', '阅读理解（单项选择）'), '单项选择');
  assert.equal(groupHeading('Reading', 'Reading - Matching Headings'), 'Matching Headings');
  assert.equal(groupHeading('Section I Vocabulary', 'Choose the best answer'), 'Choose the best answer');
  assert.equal(groupHeading('', '单项选择'), '单项选择');
});
test('只有一组题、组里有说明时，部分说明不再重复显示', () => {
  assert.equal(sectionNote({ instructions: '根据提示写一段话。', groups: [{ instructions: 'Write a short paragraph.' }] }), '');
  assert.equal(sectionNote({ instructions: '根据提示写一段话。', groups: [{ instructions: '' }] }), '根据提示写一段话。');
  assert.equal(sectionNote({ instructions: '本部分共两节。', groups: [{ instructions: 'A' }, { instructions: 'B' }] }), '本部分共两节。');
});test('部分标题已写技能时不再显示技能标签；说明里写了字数时卷面不另起一行', () => {
  assert.equal(showSkillBadge('阅读', '阅读'), false);
  assert.equal(showSkillBadge('阅读理解', '阅读'), false);
  assert.equal(showSkillBadge('Part 1', '阅读'), true);
  assert.equal(wordLimitStated('根据题目要求写一段话，25–40 个词。', 25, 40), true);
  assert.equal(wordLimitStated('Write a short paragraph.', 25, 40), false);
  assert.equal(wordLimitStated('写 30 词左右。', null, 30), true);
  assert.equal(wordLimitStated('写一段话。', null, null), false);
});