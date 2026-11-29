import { test } from 'node:test';
import assert from 'node:assert/strict';
import { actionNotice, dialogueMessages, dialogueTurns, focusOf, latestRecord, practiceWords, usedText, speakableText, studentText, wordState, wordsOf } from './dialogueTranscript.ts';
import { emptyTranscript } from './tutorTranscript.ts';
import { speechSentences } from './callSpeech.ts';
import type { PiMessage } from '../types/tutor.ts';
import type { DialogueSession, DialogueUse } from '../types/dialogue.ts';

const start: PiMessage = { role: 'user', content: '〔对话练习开始〕\n\n【素材】短文《A Day at the Zoo》', timestamp: 1 };
const said: PiMessage = {
  role: 'user',
  content: 'I reserved a table.\n\n〔练习状态〕这句用到：reserve（reserved）。\n还没用上：menu；已经用上：reserve 1 次\n学生说了 1 句',
  timestamp: 3,
};
const hint: PiMessage = { role: 'user', content: '〔学生点了「给我提示」〕他现在不知道怎么说：给一点帮助', timestamp: 5 };
const teacher = (timestamp: number, text: string, tools: { id: string; name: string; arguments: Record<string, unknown> }[] = []): PiMessage => ({
  role: 'assistant',
  content: [{ type: 'text', text }, ...tools.map((t) => ({ type: 'toolCall' as const, ...t }))],
  stopReason: 'stop',
  timestamp,
});

const record = (updatedAt: string, uses: DialogueUse[] = []): DialogueSession => ({
  id: 'd1',
  kind: 'passage',
  refId: 2,
  title: 'A Day at the Zoo',
  mode: 'auto',
  targets: [],
  uses,
  sentences: 1,
  lines: [],
  cards: [],
  newWords: [],
  summary: null,
  activeMs: 0,
  status: 'active',
  startedAt: '2026-11-28T01:00:00.000Z',
  updatedAt,
  completedAt: null,
});

test('学生的话去掉练习状态；开场消息不显示；按钮请求显示成提示', () => {
  assert.equal(studentText('Hello!\n\n〔练习状态〕这句没用到目标词。'), 'Hello!');
  assert.equal(studentText('Hello!'), 'Hello!');
  assert.equal(actionNotice('〔学生点了「结束」〕学生想结束'), '已请求结束练习');
  assert.equal(actionNotice('〔学生点了「给我提示」〕'), '已请求提示');
  assert.equal(actionNotice('I want to stop'), null);
  const messages = dialogueMessages([start, teacher(2, 'Hi! Who are you?'), said, hint]);
  assert.equal(messages.length, 3);
  assert.equal(messages[1].role, 'user');
  assert.equal((messages[1] as { content: string }).content, 'I reserved a table.');
  assert.equal(messages[2].role, 'custom');
});

test('轮次：练习工具不显示成步骤，回答开头显示成按钮', () => {
  const state = {
    ...emptyTranscript([
      start,
      teacher(2, 'Hi!'),
      said,
      teacher(4, 'Great! Can you say it again?', [
        { id: 't1', name: 'mcp__dialogue__review_word_use', arguments: { word: 'reserve', verdict: 'good' } },
        { id: 't4', name: 'give_feedback', arguments: { kind: 'better', better: 'reserve a table' } },
        { id: 't3', name: 'ask_to_read', arguments: { sentence: "I'd like to reserve a table." } },
        { id: 't2', name: 'suggest_answers', arguments: { answers: ["I'd like to reserve…", 'Can I…'] } },
      ]),
      { role: 'toolResult', toolCallId: 't1', toolName: 'mcp__dialogue__review_word_use', content: [], isError: false, timestamp: 4 },
      { role: 'toolResult', toolCallId: 't4', toolName: 'give_feedback', content: [], isError: false, timestamp: 4 },
      {
        role: 'toolResult',
        toolCallId: 't3',
        toolName: 'ask_to_read',
        content: [],
        details: { redlark: { step: "跟读：I'd like to reserve a table." } },
        isError: false,
        timestamp: 4,
      },
      hint,
    ]),
  };
  const turns = dialogueTurns(state);
  assert.deepEqual(
    turns.map((t) => t.role),
    ['agent', 'user', 'agent', 'notice']
  );
  const reply = turns[2];
  assert.ok(reply.role === 'agent');
  assert.equal(reply.steps.length, 0);
  // 练习工具的步骤不显示：只留下空的位置（朗读据此知道前面那段说完了）
  assert.ok(reply.items.every((i) => i.kind === 'text' || i.steps.length === 0));
  // 以前的练习里的跟读（已经去掉的功能）也不显示
  assert.ok(!reply.items.some((i) => i.kind === 'text' && i.text.includes('跟读')));
  assert.deepEqual(reply.suggestions, ["I'd like to reserve…", 'Can I…']);
  const notice = turns[3];
  assert.ok(notice.role === 'notice' && notice.text === '已请求提示');
  // 还没确认的按钮请求不显示成学生的话
  const pending = dialogueTurns({ ...emptyTranscript([]), pendingUser: { text: '〔学生点了「结束」〕', images: [], files: [] } });
  assert.equal(pending.filter((t) => t.role === 'user').length, 0);
});

test('最新的练习记录：取工具结果里更新的那份，别的练习的不要', () => {
  const current = record('2026-11-28T01:00:01.000Z');
  const newer = record('2026-11-28T01:00:05.000Z', [{ word: 'reserve', form: 'reserved', sentence: 'I reserved a table.', index: 1, at: '', verdict: 'good' }]);
  const other = { ...record('2026-11-28T02:00:00.000Z'), id: 'd2' };
  const state = emptyTranscript([
    { role: 'toolResult', toolCallId: 't1', toolName: 'mcp__dialogue__review_word_use', content: [], details: { redlark: { dialogue: newer } }, isError: false, timestamp: 4 },
    { role: 'toolResult', toolCallId: 't2', toolName: 'mcp__dialogue__give_feedback', content: [], details: { redlark: { dialogue: other } }, isError: false, timestamp: 5 },
  ]);
  assert.equal(latestRecord(state, current)?.updatedAt, newer.updatedAt);
  // 学生刚发的一句返回的记录更新：保留它
  const fresher = record('2026-11-28T01:00:09.000Z');
  assert.equal(latestRecord(state, fresher), fresher);
  // 工具正在进行、details 里已经带着记录
  const live = { ...emptyTranscript([]), tools: { t9: { status: 'done' as const, details: { redlark: { dialogue: newer } } } } };
  assert.equal(latestRecord(live, current)?.updatedAt, newer.updatedAt);
});

test('词卡状态：用对的优先，有没评价的算用上了', () => {
  const use = (verdict?: DialogueUse['verdict']): DialogueUse => ({ word: 'menu', form: 'menu', sentence: '', index: 1, at: '', verdict });
  assert.equal(wordState('menu', []), 'unused');
  assert.equal(wordState('menu', [use()]), 'used');
  assert.equal(wordState('menu', [use('wrong'), use('good')]), 'good');
  assert.equal(wordState('menu', [use('wrong'), use()]), 'used');
  assert.equal(wordState('menu', [use('wrong'), use('awkward')]), 'awkward');
  assert.equal(wordState('menu', [use('wrong')]), 'wrong');
});

test('英文词：保留撇号', () => {
  assert.deepEqual(wordsOf("I can't, sorry!"), ['I', "can't", 'sorry']);
});

test('朗读老师的话：只读英文', () => {
  assert.equal(
    speakableText('Hi! I\'m **Sam**, a zoo guide. Are you *Tom*?（你好！你是汤姆吗？）\n\n（我是导游。）\n- Look! It\'s a giraffe!'),
    "Hi! I'm Sam, a zoo guide. Are you Tom? Look! It's a giraffe!"
  );
  assert.equal(speakableText('今天表现很棒！🎉\n- **giraffe**：你两次都答对了！'), '');
  assert.equal(speakableText('Say it with me (slowly): *a small toy elephant*.'), 'Say it with me (slowly): a small toy elephant.');
});

test('朗读：英文行里夹的中文、程序的标记不读', () => {
  assert.equal(speakableText('Great job! 〔跟读〕Say it after me: I reserved a table.'), 'Great job! Say it after me: I reserved a table.');
  assert.equal(speakableText('You can say reserve 预订 here.'), 'You can say reserve here.');
  assert.equal(speakableText('Nice！ Next one？'), 'Nice! Next one?');
  assert.equal(speakableText('跟读：I like apples.'), 'I like apples.');
  assert.equal(speakableText('[Part 2] Let us read on.'), '[Part 2] Let us read on.', '英文的方括号照读');
});

test('优先练的词：以前的练习没有标记时全部算', () => {
  const t = (word: string, focus?: boolean) => ({ word, meaning: '', status: 'new' as const, focus });
  assert.deepEqual(focusOf([t('a'), t('b')]).map((x) => x.word), ['a', 'b']);
  assert.deepEqual(focusOf([t('a', true), t('b')]).map((x) => x.word), ['a']);
});

test('小结里的词：优先练的都列，别的只列用上的；用上几个按全部的词算', () => {
  const t = (word: string, focus?: boolean) => ({ word, meaning: '', status: 'new' as const, focus });
  const use = (word: string) => ({ word, form: word, sentence: '', index: 1, at: '' });
  const targets = [t('a', true), t('b', true), t('c'), t('d')];
  const p = practiceWords(targets, [use('a'), use('d')]);
  assert.deepEqual(p.words.map((w) => w.word), ['a', 'b', 'd']);
  assert.deepEqual([p.used, p.focusUsed, p.focusTotal], [2, 1, 2]);
  assert.equal(usedText(targets, [use('a'), use('d')]), '用上 2 个词（优先练的 1/2）');
  // 以前的练习（全部算优先练）
  assert.equal(usedText([t('a'), t('b')], [use('a')]), '用上 1/2 个词');
  assert.equal(usedText([], []), '');
});

test('一轮里调用工具后接着说：还是同一轮（同一个 key），朗读接着往后读，不重读、不清掉', () => {
  // 真实的一轮：第一条回答说完调用工具（stopReason toolUse），工具结果回来后接着写第二条（还在写，是 partial）
  const spoke = { ...teacher(4, 'Nice! You used reserve.', [{ id: 'r1', name: 'review_word_use', arguments: {} }]), stopReason: 'toolUse' } as PiMessage;
  const toolResult: PiMessage = { role: 'toolResult', toolCallId: 'r1', toolName: 'review_word_use', content: [], isError: false, timestamp: 5 };
  const writing = { role: 'assistant', content: [{ type: 'text', text: 'What did you order? Tell' }], timestamp: 6 } as never;
  const first = dialogueTurns({ ...emptyTranscript([start, said, spoke], true) });
  const second = dialogueTurns({ ...emptyTranscript([start, said, spoke, toolResult], true), partial: writing });
  const a = first[first.length - 1];
  const b = second[second.length - 1];
  assert.ok(a.role === 'agent' && b.role === 'agent');
  assert.equal(a.key, b.key, '同一轮');
  assert.equal(second.filter((t) => t.role === 'agent').length, first.filter((t) => t.role === 'agent').length, '没有另起一轮');
  const before = speechSentences(a);
  const after = speechSentences(b);
  assert.deepEqual(before, ['Nice! You used reserve.']);
  assert.deepEqual(after, ['Nice! You used reserve.', 'What did you order?'], '前面读过的不变，接着往后读');
});
