import { test } from 'node:test';
import assert from 'node:assert/strict';
import { fixPrototypeNames, gradeProblems, groupCheckProblems, groupCopyProblems, inferParamsPrototype, itemsProblems, layoutProblems, normalizeExamArgs, paramsShapeProblems, planProblems } from './exam.ts';

type Plan = Parameters<typeof planProblems>[0];
type Items = Parameters<typeof itemsProblems>[0];

const plan = (): Plan => ({
  understanding: '雅思学术类阅读一篇，三组题。',
  sections: [
    {
      skill: 'reading',
      title: 'Reading Passage 1',
      timeLimitSec: 1200,
      conversion: { kind: 'linear', max: 9 },
      groups: [
        {
          typeName: 'Matching Headings',
          instructions: 'Choose the correct heading for each paragraph.',
          params: { prototype: 'match', reuse: false },
          count: 4,
          points: 1,
          material: { source: 'new_passage', brief: 'An academic text about urban farming, 700 words', key: 'p1' },
        },
        {
          typeName: 'True / False / Not Given',
          instructions: 'Write TRUE, FALSE or NOT GIVEN.',
          params: { prototype: 'select', options: ['True', 'False', 'Not Given'] },
          count: 3,
          points: 1,
          material: { source: 'new_passage', key: 'p1' },
        },
      ],
    },
  ],
  scale: { label: '雅思阅读', aggregate: { kind: 'average', roundTo: 0.5 } },
});

test('规划：选项池与版式可以留到出题时写；同一篇新文章的几组共用 key', () => {
  assert.deepEqual(planProblems(plan()), []);
});

test('规划：缺材料、放错部分、取平均缺换算、共用 key 没写 brief 都会指出', () => {
  const p = plan();
  p.sections[0].groups[0].material = { source: 'new_passage', key: 'p2' };
  p.sections[0].conversion = undefined;
  p.sections.push({
    skill: 'listening',
    title: 'Listening',
    conversion: { kind: 'linear', max: 9 },
    groups: [{ typeName: 'Speak here', instructions: '', params: { prototype: 'speak', mode: 'respond', speakSec: 60 }, count: 1, points: 1, material: { source: 'none' } }],
  });
  const problems = planProblems(p).join('\n');
  assert.match(problems, /新文章「p2」没有一组写了 brief/);
  assert.match(problems, /取平均时每个部分都要有 conversion/);
  assert.match(problems, /口头作答只能放在口语部分/);
  assert.match(problems, /听力题组要有材料/);
  assert.match(problems, /回答题要有评分维度/);
});

test('出题：匹配要写选项池、答案不重复；填空的版式与 blank 对上', () => {
  const ok: Items = {
    expected_count: 2,
    params: { prototype: 'fill', layout: 'Name: [[1]]\n\nDay: [[2]]', maxWords: 2 },
    items: [
      { content: { prototype: 'fill', blank: 1 }, answer: { prototype: 'fill', accepted: ['Sarah Lee'] } },
      { content: { prototype: 'fill', blank: 2 }, answer: { prototype: 'fill', accepted: ['Monday'] } },
    ],
  };
  assert.deepEqual(itemsProblems(ok), []);

  const bad: Items = {
    expected_count: 2,
    params: { prototype: 'match', reuse: false, bank: [{ key: 'i', text: 'A' }, { key: 'ii', text: 'B' }] },
    items: [
      { content: { prototype: 'match', prompt: 'Paragraph A' }, answer: { prototype: 'match', key: 'i' } },
      { content: { prototype: 'match', prompt: 'Paragraph B' }, answer: { prototype: 'match', key: 'I' } },
    ],
  };
  assert.match(itemsProblems(bad).join('\n'), /第 2 题：选项不能重复使用/);

  const wrongBlanks: Items = { ...ok, items: [ok.items[0], { ...ok.items[1], content: { prototype: 'fill', blank: 1 } }] };
  const text = itemsProblems(wrongBlanks).join('\n');
  assert.match(text, /blank 编号重复/);
  assert.match(text, /各题的 blank 要正好是 1 到 2/);
});

test('出题：单选只能一个答案，排序不能已经是正确顺序', () => {
  const sub: Items = {
    expected_count: 2,
    params: { prototype: 'select', options: ['True', 'False', 'Not Given'] },
    items: [
      { content: { prototype: 'select', stem: 'A' }, answer: { prototype: 'select', correct: [0, 1] } },
      { content: { prototype: 'select', stem: 'B' }, answer: { prototype: 'select', correct: [3] } },
    ],
  };
  const text = itemsProblems(sub).join('\n');
  assert.match(text, /第 1 题：单选题只能有一个正确答案/);
  assert.match(text, /第 2 题：correct 要是选项的下标/);

  const order: Items = {
    expected_count: 1,
    params: { prototype: 'order' },
    items: [{ content: { prototype: 'order', segments: ['a', 'b', 'c'] }, answer: { prototype: 'order', order: [0, 1, 2] } }],
  };
  assert.match(itemsProblems(order).join('\n'), /显示的顺序不能已经是正确顺序/);
});

test("参数整理：拆掉 {item: [...]} 包装、数字字符串转成数字（走查时 MiniMax 连续 12 次这样交）", () => {
  const raw = {
    expected_count: "5",
    params: { prototype: "fill", maxWords: "2", bank: { item: { item: ["plan", "focus"] } }, layout: "A [[1]] B" },
    items: { item: [{ content: { prototype: "fill", blank: "1" }, answer: { prototype: "fill", accepted: { item: "plan" } } }] },
  };
  assert.deepEqual(normalizeExamArgs(raw), {
    expected_count: 5,
    params: { prototype: "fill", maxWords: 2, bank: ["plan", "focus"], layout: "A [[1]] B" },
    items: [{ content: { prototype: "fill", blank: 1 }, answer: { prototype: "fill", accepted: ["plan"] } }],
  });
  // 文字里的数字不动；选择题答案下标数组照样转
  assert.deepEqual(normalizeExamArgs({ stem: "2", answer: { correct: ["1", 2] } }), { stem: "2", answer: { correct: [1, 2] } });
});

// ==================== 照原卷录入 ====================

type Layout = Parameters<typeof layoutProblems>[0];
type GroupCopy = Parameters<typeof groupCopyProblems>[0];

const layout = (): Layout => ({
  title: 'Unit 3 课堂练习',
  answerPages: [],
  skipped: [],
  sections: [
    {
      skill: 'language',
      title: 'Section I Vocabulary',
      groups: [{ typeName: '单项选择', instructions: 'Choose the best answer.', params: { prototype: 'select' }, count: 4, points: null, pages: [1], material: 'none' }],
    },
    {
      skill: 'listening',
      title: 'Section II Listening',
      groups: [{ typeName: '听对话', instructions: '', params: { prototype: 'select' }, count: 2, pages: [2], material: 'script', scriptPages: [] }],
    },
  ],
});

test('原卷版面：合格的通过；听力要标 script、页码不能空', () => {
  assert.deepEqual(layoutProblems(layout()), []);
  const bad = layout();
  bad.sections[1].groups[0].material = 'none';
  bad.sections[0].groups[0].pages = [];
  const p = layoutProblems(bad);
  assert.ok(p.some(x => x.includes('听力题组的 material 要是 script')), p.join('\n'));
  assert.ok(p.some(x => x.includes('pages 至少写一页')), p.join('\n'));
  const empty = { ...layout(), sections: [] };
  assert.ok(layoutProblems(empty).some(x => x.includes('skipped')));
});

const copy = (): GroupCopy => ({
  expected_count: 2,
  params: { prototype: 'select', options: ['T', 'F'] },
  items: [
    { label: '3', content: { prototype: 'select', stem: 'Lian likes leather.' }, answer: { prototype: 'select', correct: [0] }, answerFrom: 'paper' },
    { label: '4', content: { prototype: 'select', stem: 'Linen is warm.' }, answer: { prototype: 'select', correct: [1] }, answerFrom: 'ai', figure: { page: 2, rect: [0.1, 0.1, 0.5, 0.4] } },
  ],
});

test('照抄一组：原题号要有且不重复，插图方框要合理', () => {
  assert.deepEqual(groupCopyProblems(copy()), []);
  const dup = copy();
  dup.items[1].label = '3';
  assert.ok(groupCopyProblems(dup).some(x => x.includes('重复')));
  const noLabel = copy();
  noLabel.items[0].label = ' ';
  assert.ok(groupCopyProblems(noLabel).some(x => x.includes('label')));
  const badBox = copy();
  badBox.items[1].figure = { page: 2, rect: [0.6, 0.1, 0.5, 0.4] };
  assert.ok(groupCopyProblems(badBox).some(x => x.includes('figure.rect')));
  // 原型的规则照样查（如单选只能一个答案）
  const two = copy();
  two.items[0].answer.correct = [0, 1];
  assert.ok(groupCopyProblems(two).some(x => x.includes('单选')));
});

// 回归（真实模型试跑）：写作题标成 select 却带着 rubric、选词填空标成 select 带着 bank，第二遍只好编选项
test('原卷版面：参数要和原型对得上、标题看得出的技能不能标错、有文章编号就不能说没有文章', () => {
  assert.deepEqual(paramsShapeProblems({ prototype: 'select', options: ['T', 'F'], bank: [] }, 'g'), []);
  const mixed = paramsShapeProblems({ prototype: 'select', bank: ['made', 'sold'], maxWords: 1 }, 'g');
  assert.equal(mixed.length, 1);
  assert.ok(mixed[0].includes('bank / maxWords') && mixed[0].includes('fill'), mixed[0]);
  const bad = layout();
  bad.sections[0].title = 'Part D Writing 写作';
  bad.sections[0].groups[0].params = { prototype: 'select', rubric: { criteria: [{ name: '内容', max: 2 }] } } as never;
  bad.sections[0].groups[0].materialKey = 'p1';
  const p = layoutProblems(bad);
  assert.ok(p.some(x => x.includes('标题看得出这部分考 writing')), p.join('\n'));
  assert.ok(p.some(x => x.includes('却写了 rubric')), p.join('\n'));
  assert.ok(p.some(x => x.includes('material 却是 none')), p.join('\n'));
  // 标题同时提到几种技能时不查
  const both = layout();
  both.sections[0].title = 'Reading and Writing';
  assert.ok(!layoutProblems(both).some(x => x.includes('标题看得出')));
});

// 回归（界面走查时真实录入）：写作题草稿是 select，第二遍写了写作参数却不改原型，连续退回 12 次
test('照抄一组：选择原型带着写作参数时，提示改成 write；写作部分不能标成选择', () => {
  const stuck = copy();
  (stuck.params as Record<string, unknown>).rubric = { criteria: [{ name: '内容', max: 2 }] };
  const p = groupCopyProblems(stuck);
  assert.ok(p.some(x => x.includes('改成 write') && x.includes('prototypeNote')), p.join('\n'));
  const bad = layout();
  bad.sections[0].skill = 'writing';
  bad.sections[0].title = 'Part D';
  assert.ok(layoutProblems(bad).some(x => x.includes('写作部分的题要学生自己写')));
});

// 回归（界面走查时真实录入）：写作题的字段都写对了，prototype 却总写成联合类型里的第一种 select，连续退回 12 次
test('原型名写错时按字段改过来；看不出来的不动', () => {
  const sub = {
    expected_count: 1,
    params: { prototype: 'select', rubric: { criteria: [{ name: '内容', max: 2 }] }, minWords: 40, maxWords: 60 },
    items: [{ label: '10', content: { prototype: 'select', prompt: 'Write 40-60 words.' }, answer: { prototype: 'select' }, answerFrom: 'paper' }],
  };
  const fixed = fixPrototypeNames(structuredClone(sub)) as typeof sub;
  assert.equal(fixed.params.prototype, 'write');
  assert.equal(fixed.items[0].content.prototype, 'write');
  assert.equal(fixed.items[0].answer.prototype, 'write');
  assert.deepEqual(groupCopyProblems(fixed as never), []);
  // 各原型的字段
  assert.equal(inferParamsPrototype({ prototype: 'select', mode: 'respond', speakSec: 60 }), 'speak');
  assert.equal(inferParamsPrototype({ prototype: 'select', bank: ['made', 'sold'] }), 'fill');
  assert.equal(inferParamsPrototype({ prototype: 'fill', bank: [{ key: 'A', text: 'x' }] }), 'match');
  assert.equal(inferParamsPrototype({ prototype: 'select', options: [] }), undefined);
  // 字段对得上的不动；小题内容对不上新原型时不改（交给校验退回）
  const select = { params: { prototype: 'select', options: ['T', 'F'] }, items: [{ content: { prototype: 'select', stem: 'A' }, answer: { prototype: 'select', correct: [0] } }] };
  assert.deepEqual(fixPrototypeNames(structuredClone(select)), select);
  // 版面里的每一组也整理
  const layout = { sections: [{ groups: [{ params: { prototype: 'select', rubric: { criteria: [] } } }] }] };
  assert.equal((fixPrototypeNames(layout) as typeof layout).sections[0].groups[0].params.prototype, 'write');
});
test('核对一组：全对不带 copy；改了要写改了什么和改好的整组（同样的校验）', () => {
  assert.deepEqual(groupCheckProblems({ verdict: 'ok' }), []);
  assert.ok(groupCheckProblems({ verdict: 'ok', copy: copy() }).some(x => x.includes('不要写 copy')));
  assert.deepEqual(groupCheckProblems({ verdict: 'fixed', fixes: ['第 3 题题干漏了 not'], copy: copy() }), []);
  const p = groupCheckProblems({ verdict: 'fixed', fixes: [' '] });
  assert.ok(p.some(x => x.includes('fixes')) && p.some(x => x.includes('copy')), p.join('\n'));
  const dup = copy();
  dup.items[1].label = '3';
  assert.ok(groupCheckProblems({ verdict: 'fixed', fixes: ['x'], copy: dup }).some(x => x.startsWith('copy：') && x.includes('重复')));
});
test('规划：Rust 端的上限工具当场退回（限时、分值、播放次数、换算表、评分维度、题型名、部分与题组数量、参考分）', () => {
  const p = plan();
  const s = p.sections[0];
  s.timeLimitSec = 30;
  s.conversion = { kind: 'table', steps: [{ min: 1.5, value: 9 }, { min: 0, value: 1 }] };
  s.groups[0].points = 150;
  s.groups[0].typeName = 'x'.repeat(61);
  p.sections.push({
    skill: 'listening',
    title: 'Listening',
    conversion: { kind: 'linear', max: 9 },
    groups: [{ typeName: 'Form completion', instructions: '', params: { prototype: 'fill' }, count: 3, points: 1, plays: 9, material: { source: 'new_passage', brief: 'a phone call' } }],
  });
  p.sections.push({
    skill: 'writing',
    title: 'Writing',
    conversion: { kind: 'linear', max: 9 },
    groups: [{ typeName: 'Task 1', instructions: '', params: { prototype: 'write', rubric: { criteria: [{ name: 'Task', max: 9 }, { name: ' task ', max: 9 }] } }, count: 1, points: 9, material: { source: 'none' } }],
  });
  p.scale = { label: ' ', aggregate: { kind: 'average', roundTo: 0 } };
  const problems = planProblems(p).join('\n');
  for (const want of [/timeLimitSec 要在 60–14400/, /points 要大于 0、不超过 100/, /typeName 最多 60 个字/, /plays 要在 1–5/, /得分率，要在 0 到 1/, /评分维度的 name 不能重复/, /scale 缺少 label/, /roundTo/]) {
    assert.match(problems, want);
  }
  const many = plan();
  many.scale = undefined;
  many.sections = Array.from({ length: 13 }, () => ({ ...plan().sections[0], groups: Array.from({ length: 21 }, () => plan().sections[0].groups[1]) }));
  const tooMany = planProblems(many).join('\n');
  assert.match(tooMany, /最多 12 个部分/);
  assert.match(tooMany, /最多 20 组题/);
  const steps = plan();
  steps.sections[0].conversion = { kind: 'table', steps: Array.from({ length: 41 }, (_, i) => ({ min: (40 - i) / 40, value: 40 - i })) };
  assert.match(planProblems(steps).join('\n'), /换算表要有 1–40 档/);
});

test('评分：题号要正好是 1 到 expected_count，不重复、不漏', () => {
  const g = (index: number) => ({ index, criteria: [{ name: 'Content', score: 3 }], comment: '写得清楚' });
  assert.deepEqual(gradeProblems({ expected_count: 2, grades: [g(1), g(2)] }), []);
  const bad = gradeProblems({ expected_count: 3, grades: [g(1), g(1), g(4)] }).join('\n');
  assert.match(bad, /第 1 题评了不止一次/);
  assert.match(bad, /没有第 4 题/);
  assert.match(bad, /漏评了第 2、3 题/);
});
