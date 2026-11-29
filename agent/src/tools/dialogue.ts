// 对话练习（D92 / D95）：AI 老师给学习者可以直接说的英文回答开头，以及练习工具（记下用词评价、纠正卡片、值得记下的词、小结；读素材资料）。
import { defineTool, type ExtensionAPI } from "@earendil-works/pi-coding-agent";
import { Type, type TSchema } from "typebox";
import { normalizeReplies, pinduDetails } from "./tutor.ts";

/** 对话练习工具服务在 pi 里的名字：服务端的工具为 `mcp__dialogue__<tool>`（由下面同名的本地工具转调，不直接给模型） */
export const DIALOGUE_SERVER = "dialogue";

/**
 * 这一轮老师已经开口说过话了吗（这一轮里有带文字的回答）。
 * 通话里一轮只说一段话：说完以后调用的记录工具成功了，这一轮就到此为止，不再起一次模型调用（模型常会把问题再说一遍，
 * 学生听到的是「说到一半停下来想，又接着说」）。还没开口时记录工具不结束这一轮，让老师接着说。
 */
let spoken = false;

/**
 * 对话练习：接入拼读给练习单开的 MCP 服务（地址与令牌经环境变量给出；AI 老师对话不带这两个变量）。
 * 服务的工具不直接声明给模型（codemode：只能由别的工具调用）；模型用的是下面同名的本地工具，它们转调服务的工具，
 * 记录成功、老师这一轮已经说过话时结束这一轮（`terminate`）。
 */
export function registerDialogue(pi: ExtensionAPI) {
  const url = process.env.REDLARK_DIALOGUE_MCP_URL;
  const token = process.env.REDLARK_DIALOGUE_MCP_TOKEN;
  if (!url || !token) return;
  pi.registerMcpServer(DIALOGUE_SERVER, {
    url,
    // 练习 id：拼读据此知道评价、卡片、总结记到哪一次练习
    headers: { Authorization: `Bearer ${token}`, "X-Pindu-Conversation": process.env.REDLARK_CONVERSATION_ID ?? "" },
    exposure: "codemode",
    description: "Pindu dialogue practice: record word-use reviews, correction cards, new words and the wrap-up summary; read the practice material.",
    timeout: 30,
  });
  pi.on("agent_start", () => {
    spoken = false;
  });
  pi.on("message_end", event => {
    const message = event.message as { role?: string; content?: unknown };
    if (message.role === "assistant" && hasText(message.content)) spoken = true;
  });
}

function hasText(content: unknown): boolean {
  return Array.isArray(content) && content.some(b => b && typeof b === "object" && (b as { type?: string }).type === "text" && Boolean((b as { text?: string }).text?.trim()));
}

/** 测试用：设置这一轮是否已经开口 */
export function setSpokenForTest(value: boolean) {
  spoken = value;
}

/**
 * 转调练习服务的一个工具：结果原样交给模型，拼读给界面的部分（structuredContent.redlark：这一步 + 更新后的练习记录）放进 details。
 * `record` 的工具（记下判断）成功且老师这一轮已经说过话时结束这一轮。
 */
function forward<T extends TSchema>(name: string, label: string, description: string, parameters: T, record: boolean) {
  return defineTool({
    name,
    label,
    description,
    parameters,
    async execute(_id, params, signal, _onUpdate, ctx) {
      const target = `mcp__${DIALOGUE_SERVER}__${name}`;
      let outcome = await ctx.executeTool(target, params, { signal });
      // 练习服务在会话开始时后台连接：刚开场就调用时可能还没连上，等一会儿再试（最多约 5 秒）
      for (let i = 0; i < 10 && outcome.isError && notConnected(outcome.result.content) && !signal?.aborted; i++) {
        await new Promise(resolve => setTimeout(resolve, 500));
        outcome = await ctx.executeTool(target, params, { signal });
      }
      const result = outcome.result;
      const redlark = pinduDetails(result.structuredContent) ?? (result.details as { redlark?: unknown } | undefined)?.redlark;
      return {
        content: result.content,
        details: redlark === undefined ? {} : { redlark },
        isError: outcome.isError,
        terminate: record && !outcome.isError && spoken,
      };
    },
  });
}

/** 练习服务的工具还没有（服务还没连上）：pi 的 executeTool 报 "Tool … not found" */
export function notConnected(content: unknown): boolean {
  return Array.isArray(content) && content.some(b => typeof (b as { text?: unknown })?.text === "string" && /Tool \S+ not found/.test((b as { text: string }).text));
}

const sentence = Type.Optional(Type.Integer({ minimum: 1, description: "Which of the learner's sentences (1-based, as in the practice status); leave out for the latest one" }));

export const reviewWordUseTool = forward(
  "review_word_use",
  "评价用词",
  "Record your judgement of how the learner used a word from the material's vocabulary in one of their sentences (only words the practice status says they used). Call it at least the first time each word is used and whenever a use is wrong or awkward. Call it after your spoken reply, in the same message. This is only a record: tell the learner out loud how they did.",
  Type.Object({
    word: Type.String({ description: "The vocabulary word, as listed in the practice status" }),
    sentence,
    verdict: Type.String({ description: "good (used correctly and naturally) / awkward (understandable but unnatural) / wrong (wrong meaning, part of speech or collocation)" }),
    note: Type.Optional(Type.String({ description: "One short sentence in Chinese: what was good, or what to fix" })),
  }),
  true,
);

export const giveFeedbackTool = forward(
  "give_feedback",
  "留纠正卡片",
  "Record a correction the learner can review in the summary after the call (they only hear you during the call). Use it sparingly, only for the most useful points (usually no more than 5-6 per conversation): a fine answer that could have used a practice word (missing_word), a wrong word or grammar point, a more natural expression, or something said in Chinese. Still correct the learner out loud in your reply; call this after it, in the same message.",
  Type.Object({
    kind: Type.String({ description: "missing_word / word_choice / grammar / better (more natural way to say it) / english (said it in Chinese)" }),
    sentence,
    original: Type.Optional(Type.String({ description: "The exact part of the learner's sentence to fix, copied from what they said (may be empty for missing_word / english: the whole sentence)" })),
    better: Type.String({ description: "The better / correct way to say it (English)" }),
    note: Type.Optional(Type.String({ description: "One short sentence in Chinese explaining why (only what you are sure is true)" })),
    word: Type.Optional(Type.String({ description: "The vocabulary word this card is about, if any" })),
  }),
  true,
);

export const noteNewWordTool = forward(
  "note_new_word",
  "记下新词",
  "Mark a new word or phrase (not in the material's vocabulary) that the learner needed or asked about in this conversation and is worth remembering. After the practice the learner can choose to add it to a word book. At most 10.",
  Type.Object({
    word: Type.String({ description: "English word or phrase (base form)" }),
    meaning: Type.String({ description: "Short Chinese meaning" }),
    example: Type.Optional(Type.String({ description: "An English sentence from this conversation that uses it" })),
  }),
  true,
);

const highlight = Type.Object({
  word: Type.String({ description: "A vocabulary word the learner used well" }),
  sentence: Type.Optional(Type.Integer({ minimum: 1, description: "The sentence (1-based); leave out to pick the best use from the record" })),
  note: Type.Optional(Type.String({ description: "What was good about it (Chinese, short)" })),
});

const remember = Type.Object({
  say: Type.String({ description: "An English expression worth remembering from this conversation" }),
  note: Type.Optional(Type.String({ description: "Short Chinese note" })),
});

export const finishPracticeTool = forward(
  "finish_practice",
  "写小结",
  "Wrap up the practice when its purpose is reached (or the learner is tired / stuck / the scene has ended): submit the summary shown to the learner after the call. Which words were used and the sentence count are filled in by the app. When you decide to wrap up, say a short, warm goodbye first (the call ends after it), then call this in the same message; when the learner has hung up and asks for the summary, just call this without saying anything else.",
  Type.Object({
    comment: Type.String({ description: "One sincere sentence about how the learner did (Chinese; English is fine for adults)" }),
    highlights: Type.Optional(Type.Array(highlight, { description: "Up to 5 vocabulary words the learner used well (must be words the learner actually used)" })),
    remember: Type.Optional(Type.Array(remember, { description: "Up to 4 expressions to remember" })),
    next_time: Type.Optional(Type.String({ description: "What to try next time (Chinese, short)" })),
  }),
  true,
);

export const practiceStatusTool = forward(
  "practice_status",
  "看练习进度",
  "The current practice status: which vocabulary words the learner has used (counted by the app, inflected forms included), which priority words are still unused, your reviews so far, and how many sentences. The same status is attached to every learner message; call this only if you need it again.",
  Type.Object({}),
  false,
);

export const readMaterialTool = forward(
  "read_material",
  "读资料",
  "Read one part of the practice material (text, subtitles, questions, vocabulary list...). The opening message lists the parts; the ones not shown there can be read here by number. Use it when you need content you do not have yet, e.g. to talk about a later part of the text or to look up words.",
  Type.Object({ part: Type.Integer({ minimum: 1, description: "The part number (1-based), as listed in the opening message" }) }),
  false,
);

export const searchMaterialTool = forward(
  "search_material",
  "查资料",
  "Find lines in the practice material (all parts, vocabulary included) that contain a word or phrase, case-insensitive. Use it to check whether a word is in the material's vocabulary, or to find where something is mentioned.",
  Type.Object({ query: Type.String({ minLength: 1, description: "A word or short phrase to look for" }) }),
  false,
);

/** 对话练习的本地工具（转调练习服务）：给 `agent::tasks::DIALOGUE_TOOLS` */
export const DIALOGUE_PRACTICE_TOOLS = [reviewWordUseTool, giveFeedbackTool, noteNewWordTool, finishPracticeTool, practiceStatusTool, readMaterialTool, searchMaterialTool];

/**
 * 学习者需要帮助时（孩子常需要，其他人卡住时），回答末尾给 2–3 个英文回答开头，通话界面显示在字幕下面（学生照着说下去）。
 * 调用后这一轮直接结束（terminate），把话轮交给学习者。与 AI 老师对话的 suggest_replies 同一种交付方式（details.redlark.suggestions）。
 */
export const suggestAnswersTool = defineTool({
  name: "suggest_answers",
  label: "给回答开头",
  description:
    "When the learner may need help to answer (young learners often do; others when they seem stuck), call this once at the very end of your reply: 2-3 short English sentence starters or short answers the learner could say next (shown under the subtitles of the call), in the learner's voice, matching the question you just asked. Leave room for them to find the words themselves. At most 60 characters each. This ends your turn.",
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
