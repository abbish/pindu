import { test } from 'node:test';
import assert from 'node:assert/strict';
import { applyEvent, dropAsk, emptyTranscript, openedTranscript, splitAttachments, toAsk, toTurns, type TranscriptState } from './tutorTranscript.ts';
import type { PiEvent } from '../types/tutor.ts';

const run = (events: PiEvent[], state: TranscriptState = emptyTranscript()) => events.reduce(applyEvent, state);

const user = { role: 'user' as const, content: 'itinerary 是什么意思？', timestamp: 1 };

test('流式回答：增量拼成正文，message_end 以完整消息为准', () => {
  const streaming = run([
    { type: 'agent_start' },
    { type: 'message_end', message: user },
    { type: 'message_start', message: { role: 'assistant', content: [], timestamp: 2 } },
    { type: 'message_update', assistantMessageEvent: { type: 'text_start', contentIndex: 0 } },
    { type: 'message_update', assistantMessageEvent: { type: 'text_delta', contentIndex: 0, delta: '行程' } },
    { type: 'message_update', assistantMessageEvent: { type: 'text_delta', contentIndex: 0, delta: '表' } },
  ]);
  let turns = toTurns(streaming);
  assert.equal(turns.length, 2);
  assert.deepEqual(turns[1], {
    role: 'agent',
    key: 't1',
    items: [{ kind: 'text', key: 'a2-0', text: '行程表' }],
    steps: [],
    suggestions: [],
    running: true,
    startedAt: 1,
  });

  const done = run(
    [
      {
        type: 'message_end',
        message: { role: 'assistant', content: [{ type: 'text', text: '行程表。' }], stopReason: 'stop', timestamp: 2 },
      },
      { type: 'agent_settled' },
    ],
    streaming
  );
  turns = toTurns(done);
  assert.deepEqual(turns[1].role === 'agent' && turns[1].items.map((i) => i.kind === 'text' && i.text), ['行程表。']);
  assert.equal(turns[1].role === 'agent' && turns[1].running, false);
});

test('工具调用成为步骤：说明取自 details.redlark，进行中 → 完成', () => {
  const call = { type: 'toolCall' as const, id: 'c1', name: 'mcp__pindu__find_words', arguments: {} };
  const state = run([
    { type: 'agent_start' },
    { type: 'message_end', message: user },
    { type: 'message_end', message: { role: 'assistant', content: [call], stopReason: 'toolUse', timestamp: 2 } },
    { type: 'tool_execution_start', toolCallId: 'c1', toolName: call.name },
  ]);
  let agent = toTurns(state)[1];
  assert.equal(agent.role === 'agent' && agent.steps[0].status, 'running');
  assert.equal(agent.role === 'agent' && agent.steps[0].label, '正在处理');

  const finished = run(
    [
      {
        type: 'message_end',
        message: {
          role: 'toolResult',
          toolCallId: 'c1',
          toolName: call.name,
          content: [],
          details: { redlark: { step: '查了你的词汇本：还没有学过这个词' } },
          isError: false,
          timestamp: 3,
        },
      },
    ],
    state
  );
  agent = toTurns(finished)[1];
  assert.equal(agent.role === 'agent' && agent.steps[0].label, '查了你的词汇本：还没有学过这个词');
  assert.equal(agent.role === 'agent' && agent.steps[0].status, 'done');
});

test('同一条消息重复到达只算一次；先显示没确认的消息', () => {
  const state = run([{ type: 'message_end', message: user }, { type: 'message_end', message: user }]);
  assert.equal(state.messages.length, 1);

  const pending = { ...emptyTranscript(), pendingUser: { text: '你好', images: [], files: [] } };
  assert.equal(toTurns(pending)[0].role === 'user' && toTurns(pending)[0].pending, true);
  assert.equal(run([{ type: 'message_end', message: user }], pending).pendingUser, null);
});

test('工具的提问：按顺序排队，一次答一个，结束后清掉', () => {
  const asked = run([
    { type: 'agent_start' },
    { type: 'extension_ui_request', id: 'q1', method: 'select', title: '放哪？', options: ['加进《机场英语》', '新建一个词汇本'] },
    { type: 'extension_ui_request', id: 'q2', method: 'editor', title: '改一下这段', prefill: 'Hello' },
    // 重复到达（重新打开对话时补上的）只算一次
    { type: 'extension_ui_request', id: 'q1', method: 'select', title: '放哪？', options: [] },
  ]);
  assert.deepEqual(asked.asks.map((a) => a.id), ['q1', 'q2']);
  assert.deepEqual(asked.asks[0].options, ['加进《机场英语》', '新建一个词汇本']);
  assert.equal(asked.asks[1].prefill, 'Hello');
  assert.deepEqual(dropAsk(asked, 'q1').asks.map((a) => a.id), ['q2']);
  assert.deepEqual(run([{ type: 'agent_settled' }], asked).asks, []);
  // 通知类的不算提问
  assert.deepEqual(run([{ type: 'extension_ui_request', id: 'n', method: 'notify' }]).asks, []);
  // 带超时的记下过期时刻
  assert.equal(toAsk({ id: 'c', method: 'confirm', title: '确定？', timeout: 5000 }, 1000)?.expiresAt, 6000);
});

test('停止：没有结果的步骤显示为已停止（不算出错），回答标记已停止', () => {
  const call = { type: 'toolCall' as const, id: 'c1', name: 'view_image', arguments: { reason: '看一下截图' } };
  const state = run([
    { type: 'message_end', message: user },
    { type: 'message_end', message: { role: 'assistant', content: [call], stopReason: 'aborted', timestamp: 2 } },
  ]);
  const agent = toTurns(state)[1];
  assert.equal(agent.role === 'agent' && agent.stopped, true);
  assert.equal(agent.role === 'agent' && agent.steps[0].status, 'skipped');
  assert.equal(agent.role === 'agent' && agent.steps[0].label, '看一下截图（已停止）');
});

test('附件标记：拆成正文与文件名', () => {
  assert.deepEqual(splitAttachments('看看这份讲义\n\n〔附件：讲义.pdf、讲义-image1.png〕'), {
    text: '看看这份讲义',
    files: ['讲义.pdf', '讲义-image1.png'],
  });
  assert.deepEqual(splitAttachments('〔附件：a.pdf〕'), { text: '', files: ['a.pdf'] });
  assert.deepEqual(splitAttachments('没有附件'), { text: '没有附件', files: [] });
});

test('说的话与工具调用按发生顺序排列，连着的工具调用成一组', () => {
  const read = (id: string) => ({
    type: 'toolCall' as const,
    id,
    name: 'mcp__pindu__list_word_books',
    arguments: { reason: '看看你有哪些词汇本' },
  });
  const state = run([
    { type: 'agent_start' },
    { type: 'message_end', message: user },
    {
      type: 'message_end',
      message: {
        role: 'assistant',
        content: [{ type: 'text', text: '我先看看你的素材。' }, read('c1'), read('c2')],
        stopReason: 'toolUse',
        timestamp: 2,
      },
    },
    { type: 'tool_execution_start', toolCallId: 'c1', toolName: 'mcp__pindu__list_word_books' },
  ]);
  const agent = toTurns(state)[1];
  assert.ok(agent.role === 'agent');
  assert.deepEqual(
    agent.items.map((i) => i.kind),
    ['text', 'steps']
  );
  const group = agent.items[1];
  assert.ok(group.kind === 'steps');
  // 进行中显示模型写的调用意图
  assert.deepEqual(group.steps.map((s) => s.label), ['看看你有哪些词汇本', '看看你有哪些词汇本']);
});

test('读 skill 显示成看了哪类做法', () => {
  const call = {
    type: 'toolCall' as const,
    id: 'r1',
    name: 'read',
    arguments: { path: '/data/agent/skills/tutor-passages/SKILL.md' },
  };
  const state = run([
    { type: 'message_end', message: user },
    { type: 'message_end', message: { role: 'assistant', content: [call], stopReason: 'toolUse', timestamp: 2 } },
    {
      type: 'message_end',
      message: { role: 'toolResult', toolCallId: 'r1', toolName: 'read', content: [], isError: false, timestamp: 3 },
    },
  ]);
  const agent = toTurns(state)[1];
  assert.equal(agent.role === 'agent' && agent.steps[0].label, '看了「短文与题组」的做法');
});

test('排队的消息：按 pi 的完整队列显示，结束时清空', () => {
  const queued = run([
    { type: 'agent_start' },
    { type: 'queue_update', steering: ['再简单一点', '加个例句'], followUp: [] },
  ]);
  assert.deepEqual(queued.queue, ['再简单一点', '加个例句']);
  assert.deepEqual(run([{ type: 'queue_update', steering: ['加个例句'], followUp: [] }], queued).queue, ['加个例句']);
  assert.deepEqual(run([{ type: 'agent_settled' }], queued).queue, []);
});

test('推荐下一步来自 suggest_replies 工具；它和起标题都不算步骤', () => {
  const done = run([
    { type: 'message_end', message: user },
    {
      type: 'message_end',
      message: {
        role: 'assistant',
        content: [
          { type: 'text', text: '行程表的意思。' },
          { type: 'toolCall', id: 't', name: 'name_conversation', arguments: { title: '查 itinerary' } },
          { type: 'toolCall', id: 's', name: 'suggest_replies', arguments: { replies: ['用它造个句子', '再来两个例句'] } },
        ],
        stopReason: 'toolUse',
        timestamp: 2,
      },
    },
  ]);
  const agent = toTurns(done)[1];
  assert.ok(agent.role === 'agent');
  assert.deepEqual(agent.suggestions, ['用它造个句子', '再来两个例句']);
  assert.deepEqual(agent.steps, []);
  assert.deepEqual(agent.items.map((i) => i.kind), ['text']);
});

test('一轮的用时：学习者发出到最后一条回答', () => {
  const state = run([
    { type: 'message_end', message: { role: 'user', content: '考考我', timestamp: 1_000 } },
    { type: 'message_end', message: { role: 'assistant', content: [], stopReason: 'toolUse', timestamp: 4_000 } },
    { type: 'message_end', message: { role: 'assistant', content: [{ type: 'text', text: '第 1 题' }], stopReason: 'stop', timestamp: 13_000 } },
  ]);
  const agent = toTurns(state)[1];
  assert.equal(agent.role === 'agent' && agent.seconds, 12);
});

test('后台任务结束的通知显示成系统提示，AI 老师接着说的话另起一轮', () => {
  const state = run([
    { type: 'message_end', message: user },
    { type: 'message_end', message: { role: 'assistant', content: [{ type: 'text', text: '存好了，正在翻译。' }], stopReason: 'stop', timestamp: 2 } },
    {
      type: 'message_end',
      message: { role: 'custom', customType: 'pindu-job', content: '后台任务完成：导入短文 · A Day', display: true, timestamp: 3 },
    },
    { type: 'message_end', message: { role: 'assistant', content: [{ type: 'text', text: '翻译好了，要出题吗？' }], stopReason: 'stop', timestamp: 4 } },
  ]);
  const turns = toTurns(state);
  assert.deepEqual(turns.map((t) => t.role), ['user', 'agent', 'notice', 'agent']);
  assert.equal(turns[2].role === 'notice' && turns[2].text, '后台任务完成：导入短文 · A Day');
});

test('后台任务通知显示给学习者的那句，不显示给模型附的内部编号', () => {
  const notice = {
    role: 'custom' as const,
    customType: 'pindu-job',
    content: '后台任务完成：导入短文 · A Day\n(passage id for tools only: 15; never mention ids to the learner)',
    display: true,
    details: { text: '后台任务完成：导入短文 · A Day' },
    timestamp: 3,
  };
  const turns = toTurns(run([{ type: 'message_end', message: user }, { type: 'message_end', message: notice }]));
  assert.equal(turns[1].role === 'notice' && turns[1].text, '后台任务完成：导入短文 · A Day');
});

test('自动重试成功后不显示前面那次的错误', () => {
  const failed = { role: 'assistant' as const, content: [], stopReason: 'error' as const, errorMessage: '429 {"error":{"type":"rate_limit_error"}}', timestamp: 2 };
  const ok = { role: 'assistant' as const, content: [{ type: 'text' as const, text: '今天可以做的练习有……' }], stopReason: 'stop' as const, timestamp: 3 };
  const retried = toTurns(run([{ type: 'message_end', message: user }, { type: 'message_end', message: failed }, { type: 'message_end', message: ok }]));
  assert.equal(retried[1].role === 'agent' && retried[1].error, undefined);
  const gaveUp = toTurns(run([{ type: 'message_end', message: user }, { type: 'message_end', message: failed }]));
  assert.equal(gaveUp[1].role === 'agent' && gaveUp[1].error, failed.errorMessage);
  // 还在重试：不显示
  const retrying = toTurns(run([{ type: 'agent_start' }, { type: 'message_end', message: user }, { type: 'message_end', message: failed }, { type: 'auto_retry_start' }]));
  assert.equal(retrying[1].role === 'agent' && retrying[1].error, undefined);
});

test('回答写到一半时打开对话：从快照接着显示，打开期间的事件只补快照之后的，不重复也不缺', () => {
  const delta = (text: string): PiEvent => ({ type: 'message_update', assistantMessageEvent: { type: 'text_delta', contentIndex: 0, delta: text } });
  const opened = {
    messages: [user],
    running: true,
    seq: 10,
    replay: [
      { type: 'message_start', message: { role: 'assistant', content: [{ type: 'text', text: '行程' }], timestamp: 2 } },
      { type: 'queue_update', steering: ['再举个例子'], followUp: [] },
      { type: 'auto_retry_start' },
    ] as PiEvent[],
  };
  // 序号 10 的「程」已经在快照里；11 起是快照之后的
  const state = openedTranscript(opened, [], [
    { seq: 10, event: delta('程') },
    { seq: 11, event: delta('表') },
    { seq: 12, event: { type: 'auto_retry_end' } },
  ]);
  const turns = toTurns(state);
  assert.deepEqual(turns[1].role === 'agent' && turns[1].items.map((i) => i.kind === 'text' && i.text), ['行程表']);
  assert.equal(turns[1].role === 'agent' && turns[1].running, true);
  assert.deepEqual(state.queue, ['再举个例子']);
  assert.equal(state.notice, null);

  // 写完：以完整消息为准，不留半截
  const done = run([{ type: 'message_end', message: { role: 'assistant', content: [{ type: 'text', text: '行程表。' }], stopReason: 'stop', timestamp: 2 } }], state);
  assert.equal(done.partial, null);
  assert.equal(done.messages.length, 2);
});

test('打开时已经写完的回答：快照里没有半截，pi 的消息里已有的不重复', () => {
  const answer = { role: 'assistant' as const, content: [{ type: 'text' as const, text: '行程表。' }], stopReason: 'stop', timestamp: 2 };
  const state = openedTranscript({ messages: [user, answer], running: false, seq: 20, replay: [] }, [], [
    { seq: 21, event: { type: 'message_end', message: answer } },
  ]);
  assert.equal(state.messages.length, 2);
  assert.equal(state.partial, null);
});

test('没成功的工具调用：找工具、参数格式不对不显示；核对后改写、没同意、只查看不算出错；真正失败才是出错', () => {
  const call = (id: string, name: string, reason: string) => ({ type: 'toolCall' as const, id, name, arguments: { reason } });
  const fail = (id: string, name: string, text: string, details?: unknown) => ({
    type: 'message_end' as const,
    message: { role: 'toolResult' as const, toolCallId: id, toolName: name, content: [{ type: 'text' as const, text }], details, isError: true, timestamp: 3 },
  });
  const state = run([
    { type: 'message_end', message: user },
    {
      type: 'message_end',
      message: {
        role: 'assistant',
        content: [
          call('a', 'mcp__pindu__create_question_set', '给短文出题'),
          call('b', 'mcp__pindu__save_passage', '保存短文'),
          call('c', 'mcp__pindu__save_passage', '保存短文'),
          call('d', 'mcp__pindu__delete_words', '删除 itinerary'),
          call('e', 'mcp__pindu__create_plan', '建计划'),
          call('f', 'mcp__pindu__get_plan', '看计划'),
          call('g', 'mcp__pindu__save_passage', '保存短文'),
        ],
        stopReason: 'toolUse',
        timestamp: 2,
      },
    },
    fail('a', 'mcp__pindu__create_question_set', 'Tool mcp__pindu__create_question_set not found'),
    fail('b', 'mcp__pindu__save_passage', 'Validation failed for tool "mcp__pindu__save_passage":\n  - text: required'),
    fail('c', 'mcp__pindu__save_passage', '这些词没有出现在正文里：report', { redlark: { step: '核对词汇：report 还没写进正文，重新整理', check: true } }),
    fail('d', 'mcp__pindu__delete_words', 'The learner did not confirm, so nothing was changed. Do not retry unless they ask again.'),
    fail('e', 'mcp__pindu__create_plan', 'The learner set the AI teacher to view only, so nothing in Pindu can be created, changed or deleted.'),
    fail('f', 'mcp__pindu__get_plan', '没能查看计划：数据库出错', { redlark: { step: '没能查看计划：数据库出错' } }),
    {
      type: 'message_end',
      message: {
        role: 'toolResult',
        toolCallId: 'g',
        toolName: 'mcp__pindu__save_passage',
        content: [{ type: 'text', text: '{}' }],
        details: { redlark: { step: '开始整理短文' } },
        isError: false,
        timestamp: 4,
      },
    },
  ]);
  const agent = toTurns(state)[1];
  assert.deepEqual(
    agent.role === 'agent' && agent.steps.map((s) => [s.status, s.label]),
    [
      ['revised', '核对词汇：report 还没写进正文，重新整理'],
      ['skipped', '删除 itinerary（你没有同意，没有改动）'],
      ['skipped', '建计划（只查看，没有改动）'],
      ['error', '没能查看计划：数据库出错'],
      ['done', '开始整理短文'],
    ]
  );
});

test('核对后没有再交（AI 放弃了）：这一步就是没做成', () => {
  const state = run([
    { type: 'message_end', message: user },
    {
      type: 'message_end',
      message: {
        role: 'assistant',
        content: [{ type: 'toolCall', id: 'c', name: 'mcp__pindu__save_passage', arguments: { reason: '保存短文' } }],
        stopReason: 'toolUse',
        timestamp: 2,
      },
    },
    {
      type: 'message_end',
      message: {
        role: 'toolResult',
        toolCallId: 'c',
        toolName: 'mcp__pindu__save_passage',
        content: [{ type: 'text', text: '这些词没有出现在正文里：report' }],
        details: { redlark: { step: '核对词汇：report 还没写进正文，重新整理', check: true } },
        isError: true,
        timestamp: 3,
      },
    },
    { type: 'message_end', message: { role: 'assistant', content: [{ type: 'text', text: '没能存好。' }], stopReason: 'stop', timestamp: 4 } },
  ]);
  const agent = toTurns(state)[1];
  assert.deepEqual(agent.role === 'agent' && agent.steps.map((s) => s.status), ['error']);
});

test('一轮的 key 从正在写到写完不变；后台任务通知开始的新运行另起一轮，不把上一轮改回进行中', () => {
  const answer = { role: 'assistant' as const, content: [{ type: 'text' as const, text: '行程表。' }], stopReason: 'stop', timestamp: 2 };
  const streaming = run([
    { type: 'agent_start' },
    { type: 'message_end', message: user },
    { type: 'message_start', message: { ...answer, content: [], stopReason: undefined } as never },
  ]);
  const before = toTurns(streaming)[1];
  const done = run([{ type: 'message_end', message: answer }], streaming);
  const after = toTurns(done)[1];
  assert.equal(before.key, after.key);
  assert.equal(before.role === 'agent' && before.items.length, 0);
  assert.equal(after.role === 'agent' && after.items[0].key, 'a2-0');
  // 回答写完、运行还没收尾：最后一轮仍是这一轮，不冒出一个空的进行中轮次（对话练习会把这一轮从头再读一遍）
  assert.equal(toTurns(done).length, 2);
  assert.equal(toTurns(done)[1].key, 't1');

  // 上一次运行结束后，通知触发的新运行（pi 先发 agent_start，通知消息随后才到）
  const next = run([{ type: 'agent_settled' }, { type: 'agent_start' }], done);
  const turns = toTurns(next);
  assert.equal(turns.length, 3);
  assert.equal(turns[1].role === 'agent' && turns[1].running, false);
  assert.equal(turns[2].role === 'agent' && turns[2].running, true);
  assert.equal(turns[2].role === 'agent' && turns[2].startedAt, undefined);
});

test('刚发出、还没确认的消息：进行中的计时不从上一个问题算起', () => {
  const state = { ...run([{ type: 'message_end', message: user }]), running: true, pendingUser: { text: '再来一个', images: [], files: [] } };
  const turns = toTurns(state);
  const agent = turns[turns.length - 1];
  assert.equal(agent.role === 'agent' && agent.startedAt, undefined);
});

test('以前停止的步骤在新一轮运行时不再转圈；进程退出后进行中的步骤不再转圈', () => {
  const call = { type: 'toolCall' as const, id: 'old', name: 'mcp__pindu__save_passage', arguments: { reason: '保存短文' } };
  const state = run([
    { type: 'message_end', message: user },
    { type: 'message_end', message: { role: 'assistant', content: [call], stopReason: 'aborted', timestamp: 2 } },
    { type: 'message_end', message: { ...user, timestamp: 5 } },
    { type: 'agent_start' },
  ]);
  const old = toTurns(state)[1];
  assert.deepEqual(old.role === 'agent' && old.steps.map((s) => s.status), ['skipped']);

  const call2 = { type: 'toolCall' as const, id: 'live', name: 'mcp__pindu__save_passage', arguments: { reason: '保存短文' } };
  const closed = run(
    [
      { type: 'message_end', message: { role: 'assistant', content: [call2], stopReason: 'toolUse', timestamp: 6 } },
      { type: 'tool_execution_start', toolCallId: 'live', toolName: 'mcp__pindu__save_passage' },
      { type: 'redlark_closed' },
    ],
    state
  );
  const turns = toTurns(closed);
  const last = turns[turns.length - 1];
  assert.deepEqual(last.role === 'agent' && last.steps.map((s) => s.status), ['skipped']);
});

test('工具刚结束、结果消息还没到：按执行事件里的说明同样分类，不先闪成出错', () => {
  const state = run([
    { type: 'agent_start' },
    { type: 'message_end', message: user },
    {
      type: 'message_end',
      message: { role: 'assistant', content: [{ type: 'toolCall', id: 'a', name: 'mcp__pindu__delete_words', arguments: { reason: '删除 itinerary' } }], stopReason: 'toolUse', timestamp: 2 },
    },
    {
      type: 'tool_execution_end',
      toolCallId: 'a',
      toolName: 'mcp__pindu__delete_words',
      isError: true,
      result: { content: [{ type: 'text', text: 'The learner did not confirm, so nothing was changed.' }] },
    },
  ]);
  const agent = toTurns(state)[1];
  assert.deepEqual(agent.role === 'agent' && agent.steps.map((s) => s.status), ['skipped']);
});

test('一轮的开始时刻：学习者发出消息的时刻（进行中显示已用时间）', () => {
  const state = run([
    { type: 'agent_start' },
    { type: 'message_end', message: user },
    { type: 'message_start', message: { role: 'assistant', content: [], timestamp: 2 } },
  ]);
  const agent = toTurns(state)[1];
  assert.equal(agent.role === 'agent' && agent.startedAt, user.timestamp);
  assert.equal(agent.role === 'agent' && agent.running, true);
});
