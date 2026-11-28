import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  answerText,
  blankOfCode,
  clusterGroups,
  completedAttempts,
  countWords,
  currentOrder,
  formatScore,
  isAnswered,
  isTimeUp,
  itemsByBlank,
  layoutMarkdown,
  moveIndex,
  nextOpenSection,
  numberItems,
  remainingMs,
  responseText,
  scoreState,
  selectOptions,
  splitBlanks,
  startSection,
  toggleChoice,
  wordLimitState,
  wordLimitText,
} from './paper.ts';
import type { ExamAttemptBrief, GroupParams, PaperGroup, PaperSection } from '../../types/exam';

test('空位：文字与 [[n]] 拆开，编号可带空格', () => {
  assert.deepEqual(splitBlanks('The [[1]] sat on the [[ 2 ]].'), [
    { kind: 'text', text: 'The ' },
    { kind: 'blank', n: 1 },
    { kind: 'text', text: ' sat on the ' },
    { kind: 'blank', n: 2 },
    { kind: 'text', text: '.' },
  ]);
  assert.deepEqual(splitBlanks('[[3]]'), [{ kind: 'blank', n: 3 }]);
  assert.deepEqual(splitBlanks('no blanks'), [{ kind: 'text', text: 'no blanks' }]);
});

test('版式：空位换成行内代码，渲染时认得出编号', () => {
  const md = layoutMarkdown('| Name | [[1]] |\n| Age | [[12]] |');
  assert.equal(md, '| Name | `⟦1⟧` |\n| Age | `⟦12⟧` |');
  // 一句一行的版式保留换行
  assert.equal(layoutMarkdown('Silk is [[1]].\nCotton is [[2]].'), 'Silk is `⟦1⟧`.  \nCotton is `⟦2⟧`.');
  assert.equal(blankOfCode('⟦12⟧'), 12);
  assert.equal(blankOfCode('code'), null);
  assert.equal(blankOfCode('⟦1⟧ and more'), null);
});

test('词数：连字符、撇号连着的算一个词', () => {
  assert.equal(countWords("It's a well-known fact, isn't it?"), 6);
  assert.equal(countWords('   '), 0);
  assert.equal(wordLimitState(120, 150, null), 'short');
  assert.equal(wordLimitState(220, 150, 200), 'long');
  assert.equal(wordLimitState(180, 150, 200), 'ok');
  assert.equal(wordLimitText(150, 200), '150–200 词');
  assert.equal(wordLimitText(150, null), '至少 150 词');
  assert.equal(wordLimitText(null, 3), '最多 3 词');
  assert.equal(wordLimitText(null, null), '');
});

test('作答是否答过：空白、空数组、没有录音都不算', () => {
  assert.equal(isAnswered(null), false);
  assert.equal(isAnswered({ prototype: 'select', chosen: [] }), false);
  assert.equal(isAnswered({ prototype: 'select', chosen: [2] }), true);
  assert.equal(isAnswered({ prototype: 'match', key: '' }), false);
  assert.equal(isAnswered({ prototype: 'fill', text: '  ' }), false);
  assert.equal(isAnswered({ prototype: 'write', text: 'Dear Sir' }), true);
  assert.equal(isAnswered({ prototype: 'order', order: [1, 0] }), true);
  assert.equal(isAnswered({ prototype: 'speak', file: null, transcript: null }), false);
  assert.equal(isAnswered({ prototype: 'speak', file: '12.wav', transcript: null }), true);
});

test('选择：共用选项优先；单选再点取消，多选按下标排好', () => {
  const shared: GroupParams = { prototype: 'select', options: ['True', 'False', 'Not Given'], multi: false, partial: false };
  const own: GroupParams = { prototype: 'select', options: [], multi: true, partial: true };
  const content = { prototype: 'select' as const, stem: 'Q', options: ['a', 'b'] };
  assert.deepEqual(selectOptions(shared, content), ['True', 'False', 'Not Given']);
  assert.deepEqual(selectOptions(own, content), ['a', 'b']);
  assert.deepEqual(toggleChoice([], 1, false), [1]);
  assert.deepEqual(toggleChoice([1], 2, false), [2]);
  assert.deepEqual(toggleChoice([1], 1, false), []);
  assert.deepEqual(toggleChoice([3], 0, true), [0, 3]);
  assert.deepEqual(toggleChoice([0, 3], 3, true), [0]);
});

test('排序：没作答按显示顺序，移动越界不动', () => {
  assert.deepEqual(currentOrder(null, 3), [0, 1, 2]);
  assert.deepEqual(currentOrder({ prototype: 'order', order: [2, 0, 1] }, 3), [2, 0, 1]);
  // 片段数对不上（改过题）时回到显示顺序
  assert.deepEqual(currentOrder({ prototype: 'order', order: [1, 0] }, 3), [0, 1, 2]);
  assert.deepEqual(moveIndex([0, 1, 2], 2, 0), [2, 0, 1]);
  assert.deepEqual(moveIndex([0, 1, 2], 0, 1), [1, 0, 2]);
  assert.deepEqual(moveIndex([0, 1, 2], 0, -1), [0, 1, 2]);
  assert.deepEqual(moveIndex([0, 1, 2], 2, 3), [0, 1, 2]);
});

test('计时：剩余时间不为负，不限时为 null', () => {
  assert.equal(remainingMs(null, 5000), null);
  assert.equal(remainingMs(60, 15_000), 45_000);
  assert.equal(remainingMs(60, 90_000), 0);
  assert.equal(isTimeUp({ timeLimitSec: 60 }, 60_000), true);
  assert.equal(isTimeUp({ timeLimitSec: null }, 1e9), false);
});

test('时间到了去后面第一个还有时间的部分，没有就该交卷', () => {
  const sections = [
    { id: 1, timeLimitSec: 60 },
    { id: 2, timeLimitSec: 60 },
    { id: 3, timeLimitSec: null },
  ];
  const elapsed: Record<number, number> = { 1: 60_000, 2: 60_000, 3: 0 };
  assert.equal(nextOpenSection(sections, (id) => elapsed[id] ?? 0, 0), 2);
  assert.equal(nextOpenSection(sections, (id) => elapsed[id] ?? 0, 2), null);
  // 打开时：上次停在的部分时间用完了，换成第一个还有时间的
  assert.equal(startSection(sections, { '1': 60_000, '2': 10 }, 1), 1);
  assert.equal(startSection(sections, { '1': 60_000 }, 1), 1);
  assert.equal(startSection(sections, { '1': 60_000, '2': 60_000 }, 2), 2);
  assert.equal(startSection(sections, { '1': 60_000, '2': 60_000 }, 1), 2);
  assert.equal(startSection(sections, {}, null), 0);
});

const group = (id: number, passageId: number | null, itemIds: number[]): PaperGroup => ({
  id,
  typeName: 'T',
  instructions: '',
  params: { prototype: 'fill', layout: null, bank: [], maxWords: null },
  points: 1,
  plays: null,
  passage: passageId == null ? null : { id: passageId, title: 'P', sentences: ['A.'], isClip: false },
  items: itemIds.map((i) => ({ id: i, content: { prototype: 'fill', blank: i, text: null } })),
});

test('连着用同一篇材料的题组合在一起，题号整卷连续', () => {
  const blocks = clusterGroups([group(1, 7, [11]), group(2, 7, [12]), group(3, null, [13]), group(4, 8, [14]), group(5, 7, [15])]);
  assert.deepEqual(
    blocks.map((b) => [b.passage?.id ?? null, b.groups.map((g) => g.id)]),
    [
      [7, [1, 2]],
      [null, [3]],
      [8, [4]],
      [7, [5]],
    ],
  );
  const sections = [
    { id: 1, groups: [group(1, null, [11, 12])] },
    { id: 2, groups: [group(2, null, [21])] },
  ] as unknown as PaperSection[];
  assert.deepEqual([...numberItems(sections)], [
    [11, '1'],
    [12, '2'],
    [21, '3'],
  ]);
  // 照原卷录入的题用原题号；没有原题号的仍按位置编
  const labelled = [
    { id: 1, groups: [{ ...group(1, null, [11, 12]), items: [{ id: 11, label: '(5)' }, { id: 12, label: ' ' }] }] },
    { id: 2, groups: [{ ...group(2, null, [21]), items: [{ id: 21, label: '1' }] }] },
  ] as unknown as PaperSection[];
  assert.deepEqual([...numberItems(labelled)], [
    [11, '(5)'],
    [12, '2'],
    [21, '1'],
  ]);
  assert.deepEqual([...itemsByBlank(group(1, null, [4, 5]).items).keys()], [4, 5]);
});

test('对比只用已交卷的作答', () => {
  const brief = (id: number, status: ExamAttemptBrief['status']) => ({ id, status }) as ExamAttemptBrief;
  assert.deepEqual(
    completedAttempts([brief(1, 'graded'), brief(2, 'in_progress'), brief(3, 'submitted')]).map((a) => a.id),
    [1, 3],
  );
});

test('分数显示与得分情况', () => {
  assert.equal(formatScore(6), '6');
  assert.equal(formatScore(6.25), '6.3');
  assert.equal(scoreState(null, 4), 'pending');
  assert.equal(scoreState(4, 4), 'full');
  assert.equal(scoreState(1.5, 4), 'partial');
  assert.equal(scoreState(0, 4), 'zero');
});

test('回看：作答与标准答案的文字', () => {
  const select: GroupParams = { prototype: 'select', options: [], multi: true, partial: false };
  const content = { prototype: 'select' as const, stem: 'Q', options: ['red', 'blue', 'green'] };
  assert.equal(responseText(select, content, { prototype: 'select', chosen: [0, 2] }), 'A. red；C. green');
  assert.equal(answerText(select, content, { prototype: 'select', correct: [1] }), 'B. blue');
  const match: GroupParams = { prototype: 'match', bank: [{ key: 'i', text: 'Heading one' }], reuse: false };
  const prompt = { prototype: 'match' as const, prompt: 'Paragraph A' };
  assert.equal(responseText(match, prompt, { prototype: 'match', key: 'i' }), 'i. Heading one');
  assert.equal(responseText(match, prompt, { prototype: 'match', key: '' }), '');
  const order: GroupParams = { prototype: 'order', partial: false };
  const segs = { prototype: 'order' as const, segments: ['b', 'a', 'c'] };
  assert.equal(answerText(order, segs, { prototype: 'order', order: [1, 0, 2] }), 'a → b → c');
  const fill: GroupParams = { prototype: 'fill', layout: null, bank: [], maxWords: 2 };
  assert.equal(answerText(fill, { prototype: 'fill', blank: 1, text: null }, { prototype: 'fill', accepted: ['car', 'a car'] }), 'car / a car');
  assert.equal(answerText(fill, { prototype: 'fill', blank: 1, text: null }, null), '');
});
