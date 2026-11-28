// 对话练习（D92）：AI 老师给学习者可以直接说的英文回答开头。
import { defineTool, type ExtensionAPI } from "@earendil-works/pi-coding-agent";
import { Type } from "typebox";
import { normalizeReplies, pinduDetails } from "./tutor.ts";

/** 对话练习工具服务在 pi 里的名字：工具为 `mcp__dialogue__<tool>`（用词评价、纠正卡片、值得记下的词、收尾总结） */
export const DIALOGUE_SERVER = "dialogue";

/**
 * 对话练习：接入拼读给练习单开的 MCP 服务（地址与令牌经环境变量给出；AI 老师对话不带这两个变量）。
 * 工具全部直接声明给模型；结果里拼读给界面的部分（structuredContent.redlark：这一步 + 更新后的练习记录）放进 details。
 */
export function registerDialogue(pi: ExtensionAPI) {
  const url = process.env.REDLARK_DIALOGUE_MCP_URL;
  const token = process.env.REDLARK_DIALOGUE_MCP_TOKEN;
  if (!url || !token) return;
  pi.registerMcpServer(DIALOGUE_SERVER, {
    url,
    // 练习 id：拼读据此知道评价、卡片、总结记到哪一次练习
    headers: { Authorization: `Bearer ${token}`, "X-Pindu-Conversation": process.env.REDLARK_CONVERSATION_ID ?? "" },
    exposure: "direct",
    description: "Pindu dialogue practice: record your word-use reviews, correction cards, new words worth remembering and the wrap-up summary for this practice.",
    timeout: 30,
  });
  pi.on("tool_result", event => {
    if (!event.toolName.startsWith(`mcp__${DIALOGUE_SERVER}__`)) return;
    const redlark = pinduDetails(event.structuredContent);
    if (!redlark) return;
    const details = (event as { details?: unknown }).details;
    return { details: { ...(details && typeof details === "object" ? details : {}), redlark } };
  });
}

/**
 * 学习者需要帮助时（孩子常需要，其他人卡住时），回答末尾给 2–3 个英文回答开头，通话界面显示在字幕下面（学生照着说下去）。
 * 调用后这一轮直接结束（terminate），把话轮交给学习者。与 AI 老师对话的 suggest_replies 同一种交付方式（details.redlark.suggestions）。
 */
export const suggestAnswersTool = defineTool({
  name: "suggest_answers",
  label: "给回答开头",
  description:
    "When the learner may need help to answer (young learners often do; others when they seem stuck), call this once at the very end of your reply: 2-3 short English sentence starters or short answers the learner could say next (shown under the subtitles of the call), in the learner's voice, matching the question you just asked. Do not put a target word they have not used yet into the starters: leave room for them to find it. At most 60 characters each. This ends your turn.",
  parameters: Type.Object({
    answers: Type.Array(Type.String({ maxLength: 80 }), { maxItems: 3 }),
  }),
  prepareArguments: (args: unknown) => ({ answers: normalizeAnswers(args) }),
  async execute(_id, { answers }) {
    return {
      content: [{ type: "text", text: "Shown to the learner." }],
      details: { redlark: { suggestions: answers } },
      terminate: true,
    };
  },
});

/** 参数整理：模型可能写成 replies / items / answer，或给一个字符串；去空、去重，每条最多 60 个字符，最多 3 条 */
export function normalizeAnswers(args: unknown): string[] {
  const a = (args && typeof args === "object" ? args : {}) as Record<string, unknown>;
  const raw = typeof args === "string" ? args : (a.answers ?? a.answer ?? a.replies ?? a.items);
  const list = (Array.isArray(raw) ? raw : raw === undefined ? [] : [raw])
    .filter((r): r is string => typeof r === "string")
    .map(r => [...r.trim()].slice(0, 60).join(""))
    .filter(Boolean);
  if (list.length > 0) return [...new Set(list)].slice(0, 3);
  // 兜底：沿用 suggest_replies 的整理（30 字以内）
  return normalizeReplies(args);
}

/** 跟读提问的标题开头：通话界面据此把学生接下来的话当成跟读（与 src/utils/dialogueTranscript.ts 的 READ_MARKER 一致） */
export const READ_MARKER = "〔跟读〕";

/**
 * 请学习者把一句英语读出来：通话界面在字幕上标出要读的句子，学生接下来说的话按这句本机评分，分数与读得不准的词作为回答交回来；学生也可能没读。
 * 经 pi 的扩展 UI（input）交给界面，和 ask_user 一样等学习者。
 */
export const askToReadTool = defineTool({
  name: "ask_to_read",
  label: "请学生读一句",
  description:
    "Ask the learner to read one English sentence aloud (usually a better expression you just taught, or a key sentence from the material). Say it in your reply first (e.g. \"Say it after me: ...\"), then call this. The learner's next utterance is scored on the device: you get the score (0-100) and the words that were not clear; the learner may skip. Use it now and then, not every turn. After the result, give one short, encouraging comment (point out at most one word to practise), then continue the conversation.",
  parameters: Type.Object({
    sentence: Type.String({ minLength: 1, maxLength: 200, description: "the English sentence to read, exactly as it should be said" }),
    why: Type.Optional(Type.String({ maxLength: 60, description: "one short line in Chinese shown with the sentence, e.g. 「跟老师读一遍」" })),
  }),
  async execute(_id, { sentence, why }, signal, _onUpdate, ctx) {
    if (!ctx.hasUI) throw new Error("no learner is available to read");
    const text = sentence.trim();
    const answer = (await ctx.ui.input(`${READ_MARKER}${text}`, why?.trim() || "读一读这句", { signal }))?.trim();
    return {
      content: [{ type: "text", text: answer ? `Reading result: ${answer}` : "The learner skipped reading it." }],
      details: { redlark: { step: answer ? `跟读：${text}` : `跟读（已跳过）：${text}` } },
    };
  },
});
