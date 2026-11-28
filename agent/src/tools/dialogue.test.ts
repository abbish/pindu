import { test } from "node:test";
import assert from "node:assert/strict";
import { normalizeAnswers, suggestAnswersTool } from "./dialogue.ts";

test("suggest_answers：整理模型常见的写法偏差", () => {
  assert.deepEqual(normalizeAnswers({ answers: [" I'd like to reserve ", "I'd like to reserve", ""] }), ["I'd like to reserve"]);
  assert.deepEqual(normalizeAnswers({ answer: "Yes, please." }), ["Yes, please."]);
  assert.deepEqual(normalizeAnswers("Maybe at seven?"), ["Maybe at seven?"]);
  assert.deepEqual(normalizeAnswers({ replies: ["a", "b", "c", "d"] }), ["a", "b", "c"]);
  assert.equal(normalizeAnswers({ answers: ["x".repeat(100)] })[0].length, 60);
  assert.deepEqual(normalizeAnswers({}), []);
});

test("suggest_answers：交给界面并结束这一轮", async () => {
  const result = await suggestAnswersTool.execute("1", { answers: ["I'd like to…"] }, undefined, undefined, undefined as never);
  assert.equal(result.terminate, true);
  assert.deepEqual(result.details, { redlark: { suggestions: ["I'd like to…"] } });
});

test("ask_to_read：把句子交给界面，学生的结果交回模型；跳过也说清楚", async () => {
  const { askToReadTool, READ_MARKER } = await import("./dialogue.ts");
  let asked = "";
  const ctx = (answer: string | undefined) =>
    ({ hasUI: true, ui: { input: async (title: string) => ((asked = title), answer) } }) as never;
  const read = await askToReadTool.execute("1", { sentence: " I'd like to reserve a table. ", why: "读一遍" }, undefined, undefined, ctx("总分 82；读得不准的词：reserve 58"));
  assert.equal(asked, `${READ_MARKER}I'd like to reserve a table.`);
  assert.match((read.content[0] as { text: string }).text, /^Reading result: 总分 82/);
  const skipped = await askToReadTool.execute("2", { sentence: "Hello." }, undefined, undefined, ctx(undefined));
  assert.equal((skipped.content[0] as { text: string }).text, "The learner skipped reading it.");
  await assert.rejects(() => askToReadTool.execute("3", { sentence: "Hi." }, undefined, undefined, { hasUI: false } as never));
});
