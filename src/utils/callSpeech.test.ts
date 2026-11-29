import { test } from 'node:test';
import assert from 'node:assert/strict';
import { bargeIn, callLines, clock, durationText, isEcho, markUses, speechSentences, splitReply, spokenSentences, turnText } from './callSpeech.ts';
import type { DialogueUse } from '../types/dialogue.ts';

test('老师的回答：英文朗读，「中：」一行做字幕', () => {
  const r = splitReply('Nice! What did you **see** at the zoo?\n中：不错！你在动物园看到了什么？');
  assert.equal(r.en, 'Nice! What did you see at the zoo?');
  assert.equal(r.zh, '不错！你在动物园看到了什么？');
  assert.deepEqual(splitReply('Hello there.'), { en: 'Hello there.', zh: '' });
  assert.equal(splitReply('Hi.\n中: 你好。').zh, '你好。');
});

test('边写边读：只切出写完的句子，前面的不变', () => {
  assert.deepEqual(spokenSentences('Great job! What did you see', false), []);
  assert.deepEqual(spokenSentences('Great job! What did you see? I saw', false), ['Great job! What did you see?']);
  assert.deepEqual(spokenSentences('Great job! What did you see? I saw a lion.', true), ['Great job! What did you see?', 'I saw a lion.']);
  // 句末标点就在最后、还没写完：等一等（可能是缩写或省略号）
  assert.deepEqual(spokenSentences('I met Mr. Brown at the gate.', false), []);
  assert.deepEqual(spokenSentences('I met Mr. Brown at the gate. Then', false), ['I met Mr. Brown at the gate.']);
  // 写完时剩下的短句单独读
  assert.deepEqual(spokenSentences('Tell me what you saw there. Okay?', true), ['Tell me what you saw there.', 'Okay?']);
  // 前缀稳定
  const partial = spokenSentences('Wow! That is a big elephant. Can you say', false);
  const full = spokenSentences('Wow! That is a big elephant. Can you say it again?', true);
  assert.deepEqual(full.slice(0, partial.length), partial);
});

test('回声：录到的是老师刚说的话', () => {
  const spoken = 'The monkeys were jumping from branch to branch. What else did you see?';
  assert.equal(isEcho('jumping from branch to branch what else', spoken), true);
  assert.equal(isEcho('I saw a big elephant near the water.', spoken), false);
  // 学生只用到老师的个别词，不算回声
  assert.equal(isEcho('I saw monkeys too.', spoken), false);
  assert.equal(isEcho('', spoken), false);
  // 插嘴回答时沿用问题里的词：有自己的话，不算回声
  assert.equal(isEcho('I saw monkeys jumping from branch to branch', spoken), false);
  assert.equal(isEcho('I think the monkeys were jumping', spoken), false);
  // 回声里识别错一个词也还是回声
  assert.equal(isEcho('the monkeys were jumping from branch to branch what else did you see', spoken), true);
});

test('字幕标出用到的目标词', () => {
  const uses: DialogueUse[] = [
    { word: 'giraffe', form: 'giraffes', sentence: '', index: 2, at: '', verdict: 'good' },
    { word: 'pick up', form: 'picked it up', sentence: '', index: 2, at: '' },
  ];
  const pieces = markUses('Two giraffes! I picked it up.', uses);
  assert.deepEqual(pieces, [
    { text: 'Two ' },
    { text: 'giraffes', use: 'good' },
    { text: '! I ' },
    { text: 'picked it up', use: 'used' },
    { text: '.' },
  ]);
  assert.deepEqual(markUses('No words here.', []), [{ text: 'No words here.' }]);
});

test('时长', () => {
  assert.equal(clock(65_000), '1:05');
  assert.equal(clock(3_725_000), '1:02:05');
  assert.equal(durationText(45_000), '45 秒');
  assert.equal(durationText(185_000), '3 分 5 秒');
  assert.equal(durationText(120_000), '2 分钟');
});

test('字幕行：老师的话分出中文，学生的话按第几句编号', () => {
  const lines = callLines([
    { role: 'agent', key: 'a1', items: [{ kind: 'text', key: 't', text: 'Hi Tom! What did you see?\n中：你好汤姆！你看到了什么？' }], steps: [], suggestions: [], running: false },
    { role: 'user', key: 'u1', text: 'I saw a giraffe.', images: [], files: [] },
    { role: 'notice', key: 'n1', text: '已请求提示' },
    { role: 'agent', key: 'a2', items: [], steps: [], suggestions: [], running: true },
    { role: 'user', key: 'u2', text: 'And a lion.', images: [], files: [], pending: true },
  ]);
  assert.deepEqual(lines, [
    { key: 'a1', who: 'teacher', en: 'Hi Tom! What did you see?', zh: '你好汤姆！你看到了什么？', running: false },
    { key: 'u1', who: 'student', text: 'I saw a giraffe.', index: 1 },
    { key: 'a2', who: 'teacher', en: '', zh: '', running: true },
    { key: 'u2', who: 'student', text: 'And a lion.', index: null },
  ]);
});

test('老师把刚才的话原样再说一遍：不重复', () => {
  const said = 'Wonderful! What do you want to see?';
  const turn = (texts: string[]) => ({
    role: 'agent' as const,
    key: 't',
    items: texts.map((text, i) => ({ kind: 'text' as const, key: String(i), text })),
    steps: [],
    suggestions: [],
    running: false,
  });
  assert.equal(turnText(turn([said, said])), said);
  // 还在写的重复（前面一段的开头）
  assert.equal(turnText(turn([said, 'Wonderful! What do'])), said);
  // 新的话照常接上
  assert.deepEqual(turnText(turn([said, 'Great reading!'])).split(/\r?\n/), [said, 'Great reading!']);
});

test('朗读：一段后面已经有工具调用或「中：」行，最后一句不等整轮结束', () => {
  const agent = (items: ({ kind: 'text'; text: string } | { kind: 'steps' })[], running: boolean) => ({
    role: 'agent' as const,
    key: 't',
    items: items.map((it, i) => (it.kind === 'text' ? { kind: 'text' as const, key: String(i), text: it.text } : { kind: 'steps' as const, key: String(i), steps: [] })),
    steps: [],
    suggestions: [],
    running,
  });
  // 还在写：最后一句先不读
  assert.deepEqual(speechSentences(agent([{ kind: 'text', text: 'Great job! You used giraffe.' }], true)), []);
  // 写出了「中：」：英文写完了
  assert.deepEqual(speechSentences(agent([{ kind: 'text', text: 'Great job! You used giraffe.\n中：真棒' }], true)), ['Great job! You used giraffe.']);
  // 后面在调用工具：这段写完了；接着写的下一段另算，前面的不变
  const first = speechSentences(agent([{ kind: 'text', text: 'Nice, okay.' }, { kind: 'steps' }], true));
  assert.deepEqual(first, ['Nice, okay.']);
  const later = speechSentences(agent([{ kind: 'text', text: 'Nice, okay.' }, { kind: 'steps' }, { kind: 'text', text: 'Now tell me more. What' }], true));
  assert.deepEqual(later, ['Nice, okay.', 'Now tell me more.']);
  // 原样重复的一段不读
  assert.deepEqual(speechSentences(agent([{ kind: 'text', text: 'Say it again.' }, { kind: 'steps' }, { kind: 'text', text: 'Say it again.' }], false)), ['Say it again.']);
});

test('打断：老师还在说时，只有学生真的开口才停下老师', () => {
  const spoken = 'Great job! Now tell me, what did you have for breakfast this morning?';
  // 回声（扬声器外放、识别错了一两个词）、没识别出字、一个词的附和：老师接着说
  assert.equal(bargeIn('now tell me what did you have for breakfast', spoken), 'echo');
  assert.equal(bargeIn('', spoken), 'noise');
  assert.equal(bargeIn('  .  ', spoken), 'noise');
  assert.equal(bargeIn('Yeah.', spoken), 'backchannel');
  assert.equal(bargeIn('OK', spoken), 'backchannel');
  // 学生说了自己的话（哪怕用了问题里的词）、请老师停一下：打断
  assert.equal(bargeIn('I had eggs and milk for breakfast.', spoken), 'interrupt');
  assert.equal(bargeIn('Wait!', spoken), 'interrupt');
  assert.equal(bargeIn('Sorry, what?', spoken), 'interrupt');
});
