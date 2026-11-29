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

test("练习工具：转调练习服务；记下成功且这一轮已经开口时结束这一轮，退回时不结束", async () => {
  const { reviewWordUseTool, readMaterialTool, setSpokenForTest } = await import("./dialogue.ts");
  const calls: [string, unknown][] = [];
  const ctx = (isError: boolean) =>
    ({
      executeTool: async (name: string, args: unknown) => {
        calls.push([name, args]);
        return {
          isError,
          result: {
            content: [{ type: "text", text: isError ? "不是这份素材里的词" : "\"ok\"" }],
            details: {},
            structuredContent: { structuredContent: { data: "ok", redlark: { step: "评价了用词", dialogue: { id: "d1" } } } },
          },
        };
      },
    }) as never;
  const args = { word: "visit", verdict: "good" };
  setSpokenForTest(true);
  const ok = await reviewWordUseTool.execute("1", args, undefined, undefined, ctx(false));
  assert.deepEqual(calls[0], ["mcp__dialogue__review_word_use", args]);
  assert.equal(ok.terminate, true);
  assert.deepEqual(ok.details, { redlark: { step: "评价了用词", dialogue: { id: "d1" } } });
  const rejected = await reviewWordUseTool.execute("2", args, undefined, undefined, ctx(true));
  assert.equal(rejected.terminate, false, "退回时让老师改了再交");
  assert.equal(rejected.isError, true);
  setSpokenForTest(false);
  const silent = await reviewWordUseTool.execute("3", args, undefined, undefined, ctx(false));
  assert.equal(silent.terminate, false, "还没开口：接着说");
  setSpokenForTest(true);
  const read = await readMaterialTool.execute("4", { part: 2 }, undefined, undefined, ctx(false));
  assert.equal(read.terminate, false, "读资料以后接着说");
  assert.equal(calls[3][0], "mcp__dialogue__read_material");
});
