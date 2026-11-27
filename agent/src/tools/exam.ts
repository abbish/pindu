// 模拟试卷的工具：submit_exam_plan（规划结构）、submit_exam_passage（写材料）、submit_exam_items（出一组题）、
// submit_exam_grade（写作 / 口语评分）、submit_exam_sample（分析样卷）。
// 作答原型只有 6 种（select / match / fill / order / write / speak），考试的题型都落到其中一种。
// 校验不通过时抛错，模型看到问题列表后改好再交；Rust 侧（crate::exam::validate）会再校验一次。

import { defineTool } from "@earendil-works/pi-coding-agent";
import { Type, type Static } from "typebox";

const fail = (problems: string[]) => {
  throw new Error(`提交未通过校验（${problems.length} 处），请修正后重新提交：\n- ${problems.join("\n- ")}`);
};

const SKILLS = ["reading", "listening", "writing", "speaking", "language"] as const;
const PROTOTYPES = ["select", "match", "fill", "order", "write", "speak"] as const;
const LEVELS = ["a1", "a2", "b1", "b2", "c1"];
const ProtoLit = Type.Union([
  Type.Literal("select"),
  Type.Literal("match"),
  Type.Literal("fill"),
  Type.Literal("order"),
  Type.Literal("write"),
  Type.Literal("speak"),
]);
const SkillLit = Type.Union([
  Type.Literal("reading"),
  Type.Literal("listening"),
  Type.Literal("writing"),
  Type.Literal("speaking"),
  Type.Literal("language"),
]);

const Criterion = Type.Object({
  name: Type.String({ description: "criterion name, e.g. Task Response / 内容" }),
  max: Type.Number({ description: "full marks of this criterion" }),
  descriptors: Type.Optional(Type.String({ description: "what each band means" })),
});
const Rubric = Type.Object({ criteria: Type.Array(Criterion) });

/** 题组参数：按原型写（与 Rust GroupParams 同形，camelCase） */
const Params = Type.Union([
  Type.Object({
    prototype: Type.Literal("select"),
    options: Type.Optional(Type.Array(Type.String(), { description: "shared options for every question, e.g. True / False / Not Given; empty = each question has its own" })),
    multi: Type.Optional(Type.Boolean()),
    partial: Type.Optional(Type.Boolean()),
  }),
  Type.Object({
    prototype: Type.Literal("match"),
    bank: Type.Optional(Type.Array(Type.Object({ key: Type.String(), text: Type.String() }), { description: "option pool; may be left empty when planning" })),
    reuse: Type.Optional(Type.Boolean({ description: "an option can be used more than once" })),
  }),
  Type.Object({
    prototype: Type.Literal("fill"),
    layout: Type.Optional(Type.Union([Type.String(), Type.Null()], { description: "Markdown layout with blanks [[1]], [[2]]…; leave empty when planning" })),
    bank: Type.Optional(Type.Array(Type.String(), { description: "word bank (banked cloze)" })),
    maxWords: Type.Optional(Type.Union([Type.Integer(), Type.Null()], { description: "max words per blank" })),
  }),
  Type.Object({ prototype: Type.Literal("order"), partial: Type.Optional(Type.Boolean()) }),
  Type.Object({
    prototype: Type.Literal("write"),
    rubric: Rubric,
    minWords: Type.Optional(Type.Union([Type.Integer(), Type.Null()])),
    maxWords: Type.Optional(Type.Union([Type.Integer(), Type.Null()])),
  }),
  Type.Object({
    prototype: Type.Literal("speak"),
    mode: Type.Union([Type.Literal("read_aloud"), Type.Literal("respond")]),
    rubric: Type.Optional(Type.Union([Rubric, Type.Null()])),
    prepSec: Type.Optional(Type.Union([Type.Integer(), Type.Null()])),
    speakSec: Type.Integer(),
  }),
]);
type ParamsT = Static<typeof Params>;

const Material = Type.Object({
  source: Type.Union([Type.Literal("none"), Type.Literal("passage"), Type.Literal("new_passage"), Type.Literal("word_book")]),
  passageId: Type.Optional(Type.Integer()),
  bookId: Type.Optional(Type.Integer()),
  brief: Type.Optional(Type.String({ description: "new_passage: genre, topic, length in English words, difficulty; for listening: dialogue or monologue, how many speakers" })),
  key: Type.Optional(Type.String({ description: "new_passage: the same key for groups that share one new passage" })),
});

const Conversion = Type.Union([
  Type.Object({ kind: Type.Literal("linear"), max: Type.Number() }),
  Type.Object({ kind: Type.Literal("table"), steps: Type.Array(Type.Object({ min: Type.Number({ description: "score ratio 0-1" }), value: Type.Number() })) }),
]);

const Group = Type.Object({
  typeName: Type.String({ description: "the exam's own name for this question type" }),
  instructions: Type.String({ description: "instructions shown to the learner" }),
  params: Params,
  count: Type.Integer(),
  points: Type.Number({ description: "points per question" }),
  material: Material,
  brief: Type.Optional(Type.String({ description: "requirements for writing the questions" })),
  plays: Type.Optional(Type.Integer({ description: "listening only: max times the audio can be played" })),
});

const Section = Type.Object({
  skill: SkillLit,
  title: Type.String(),
  instructions: Type.Optional(Type.String()),
  timeLimitSec: Type.Optional(Type.Integer()),
  conversion: Type.Optional(Conversion),
  groups: Type.Array(Group),
});

const PlanParams = Type.Object({
  understanding: Type.String({ description: "Markdown for the learner: sections, question types and counts, timing, scoring; your choices and what you are unsure about" }),
  title: Type.Optional(Type.String({ description: "a title for this mock exam" })),
  sections: Type.Array(Section),
  scale: Type.Optional(
    Type.Object({
      label: Type.String({ description: "name of the score, e.g. IELTS band / 四级总分" }),
      aggregate: Type.Union([
        Type.Object({ kind: Type.Literal("sum") }),
        Type.Object({ kind: Type.Literal("average"), roundTo: Type.Optional(Type.Number()) }),
        Type.Object({ kind: Type.Literal("linear"), max: Type.Number() }),
      ]),
    }),
  ),
});
type PlanT = Static<typeof PlanParams>;

const markers = (text: string) => [...text.matchAll(/\[\[\s*(\d+)\s*\]\]/g)].map(m => Number(m[1]));
const wordCount = (text: string) => text.trim().split(/\s+/).filter(Boolean).length;
const distinct = (xs: string[]) => new Set(xs.map(x => x.trim().toLowerCase())).size === xs.length;

/** 题组参数本身（规划与出题共用） */
export function paramsProblems(params: ParamsT, count: number, at: string, planning: boolean): string[] {
  const p: string[] = [];
  switch (params.prototype) {
    case "select": {
      const options = params.options ?? [];
      if (options.length > 0 && (options.length < 2 || options.length > 8 || !distinct(options))) p.push(`${at}：共用选项要 2–8 个且不重复`);
      break;
    }
    case "match": {
      const bank = params.bank ?? [];
      if (!planning && bank.length < 2) p.push(`${at}：选项池 bank 至少 2 个选项`);
      if (bank.length > 26) p.push(`${at}：选项池最多 26 个`);
      if (bank.length > 0 && !distinct(bank.map(b => b.key))) p.push(`${at}：选项池的 key 重复`);
      if (bank.length > 0 && !params.reuse && count > bank.length) p.push(`${at}：选项不能重复使用时，条目不能比选项多`);
      break;
    }
    case "fill": {
      if (params.maxWords != null && (params.maxWords < 1 || params.maxWords > 10)) p.push(`${at}：maxWords 要在 1–10 之间`);
      const bank = params.bank ?? [];
      if (bank.length > 0 && (bank.length < 2 || !distinct(bank))) p.push(`${at}：选词池要至少 2 个不重复的词`);
      if (params.layout) {
        const m = markers(params.layout).sort((a, b) => a - b);
        const want = Array.from({ length: count }, (_, i) => i + 1);
        if (m.join(",") !== want.join(",")) p.push(`${at}：版式里的空位要正好是 [[1]] 到 [[${count}]]，每个出现一次（现在是 ${m.join(", ") || "没有"}）`);
      }
      break;
    }
    case "write":
      if (params.rubric.criteria.length < 1 || params.rubric.criteria.length > 6) p.push(`${at}：评分维度要 1–6 个`);
      if (params.rubric.criteria.some(c => !(c.max > 0))) p.push(`${at}：每个评分维度的满分要大于 0`);
      break;
    case "speak":
      if (params.speakSec < 5 || params.speakSec > 600) p.push(`${at}：speakSec 要在 5–600 之间`);
      if (params.mode === "read_aloud" && params.speakSec > 30) p.push(`${at}：朗读题 speakSec 最多 30`);
      if (params.mode === "respond" && !params.rubric) p.push(`${at}：回答题要有评分维度 rubric`);
      break;
  }
  return p;
}

export function planProblems(plan: PlanT): string[] {
  const p: string[] = [];
  if (!plan.understanding.trim()) p.push("缺少 understanding（你对这场考试的理解）");
  if (plan.sections.length === 0) p.push("至少要有一个部分");
  const briefs = new Map<string, string>();
  plan.sections.forEach((s, i) => {
    const sat = `第 ${i + 1} 部分「${s.title}」`;
    if (s.groups.length === 0) p.push(`${sat}：至少要有一组题`);
    if (s.conversion?.kind === "table") {
      const steps = s.conversion.steps;
      if (steps.length === 0 || steps[steps.length - 1].min !== 0) p.push(`${sat}：换算表最后一档的 min 要是 0`);
      if (steps.some((st, k) => k > 0 && st.min >= steps[k - 1].min)) p.push(`${sat}：换算表的 min 要从高到低`);
    }
    s.groups.forEach((g, j) => {
      const at = `${sat}第 ${j + 1} 组「${g.typeName}」`;
      if (!g.typeName.trim()) p.push(`${at}：缺少 typeName`);
      if (g.count < 1 || g.count > 60) p.push(`${at}：count 要在 1–60 之间`);
      if (!(g.points > 0)) p.push(`${at}：points 要大于 0`);
      if (!PROTOTYPES.includes(g.params.prototype)) p.push(`${at}：未知的原型`);
      if ((s.skill === "speaking") !== (g.params.prototype === "speak")) p.push(`${at}：口头作答只能放在口语部分，口语部分也只能是口头作答`);
      if (g.plays != null && s.skill !== "listening") p.push(`${at}：plays 只用于听力部分`);
      if (s.skill === "listening" && g.material.source === "none") p.push(`${at}：听力题组要有材料`);
      if (g.material.source === "passage" && g.material.passageId == null) p.push(`${at}：material 缺少 passageId`);
      if (g.material.source === "word_book" && g.material.bookId == null) p.push(`${at}：material 缺少 bookId`);
      if (g.material.source === "new_passage") {
        const brief = g.material.brief?.trim() ?? "";
        const key = g.material.key?.trim();
        if (key) {
          if (brief) briefs.set(key, brief);
        } else if (!brief) p.push(`${at}：新文章缺少 brief`);
      }
      p.push(...paramsProblems(g.params, g.count, at, true));
    });
  });
  // 共用 key 的新文章：至少一组写了 brief
  plan.sections.forEach(s => s.groups.forEach(g => {
    const key = g.material.source === "new_passage" ? g.material.key?.trim() : undefined;
    if (key && !briefs.has(key)) p.push(`新文章「${key}」没有一组写了 brief`);
  }));
  if (plan.scale?.aggregate.kind === "average" && plan.sections.some(s => !s.conversion)) p.push("scale 取平均时每个部分都要有 conversion");
  return p;
}

/** 只该是整数 / 数字的键（模型有时写成字符串 "2"） */
const NUMBER_KEYS = new Set([
  "maxWords", "minWords", "prepSec", "speakSec", "passageId", "bookId", "count", "plays", "timeLimitSec",
  "blank", "expected_count", "index", "points", "max", "score", "min", "value", "roundTo", "correct", "order",
]);

function toNumber(v: unknown): unknown {
  return typeof v === "string" && /^-?\d+(\.\d+)?$/.test(v.trim()) ? Number(v.trim()) : v;
}

/**
 * 校验前整理模型常见的参数写法偏差（pi 的 prepareArguments），不为格式多来回几轮：
 * 有的模型把数组写成 `{"item": [...]}`（工具调用按 XML 的 <item> 转出来，还可能套几层），这里拆掉；
 * 数字键的值写成了数字字符串时转成数字。其余原样交给校验
 */
export function normalizeExamArgs(value: unknown, key?: string): unknown {
  if (Array.isArray(value)) {
    return value.map(v => (key && NUMBER_KEYS.has(key) ? toNumber(normalizeExamArgs(v)) : normalizeExamArgs(v)));
  }
  if (value && typeof value === "object") {
    const entries = Object.entries(value as Record<string, unknown>);
    if (entries.length === 1 && entries[0][0] === "item") {
      const inner = normalizeExamArgs(entries[0][1], key);
      return Array.isArray(inner) ? inner : [inner];
    }
    return Object.fromEntries(entries.map(([k, v]) => [k, normalizeExamArgs(v, k)]));
  }
  return key && NUMBER_KEYS.has(key) ? toNumber(value) : value;
}

export const submitExamPlanTool = defineTool({
  name: "submit_exam_plan",
  label: "提交试卷规划",
  description: "Submit your understanding of the exam and the whole outline of the mock exam in one call.",
  parameters: PlanParams,
  prepareArguments: (args: unknown) => normalizeExamArgs(args) as never,
  async execute(_toolCallId, params) {
    const problems = planProblems(params);
    if (problems.length > 0) fail(problems);
    return { content: [{ type: "text", text: "Accepted." }], details: params, terminate: true };
  },
});

// ==================== submit_exam_passage ====================

const PassageParams = Type.Object({
  title: Type.String(),
  level: Type.String({ description: "a1 / a2 / b1 / b2 / c1" }),
  sentences: Type.Array(
    Type.Object({
      en: Type.String(),
      zh: Type.String({ description: "Chinese translation of this sentence" }),
      paragraph: Type.Optional(Type.Boolean({ description: "true for the first sentence of a new paragraph" })),
    }),
  ),
});

export const submitExamPassageTool = defineTool({
  name: "submit_exam_passage",
  label: "提交试卷材料",
  description: "Submit the reading or listening material, one sentence per entry with its Chinese translation.",
  parameters: PassageParams,
  prepareArguments: (args: unknown) => normalizeExamArgs(args) as never,
  async execute(_toolCallId, params) {
    const p: string[] = [];
    if (!params.title.trim()) p.push("缺少 title");
    if (!LEVELS.includes(params.level.trim().toLowerCase())) p.push("level 要是 a1 / a2 / b1 / b2 / c1");
    if (params.sentences.length < 2) p.push("材料太短");
    params.sentences.forEach((s, i) => {
      if (!s.en.trim()) p.push(`第 ${i + 1} 句缺少英文`);
      if (!s.zh.trim()) p.push(`第 ${i + 1} 句缺少中文`);
    });
    if (p.length > 0) fail(p);
    return { content: [{ type: "text", text: "Accepted." }], details: params, terminate: true };
  },
});

// ==================== submit_exam_items ====================

const Item = Type.Object({
  content: Type.Object(
    {
      prototype: ProtoLit,
      stem: Type.Optional(Type.String()),
      options: Type.Optional(Type.Array(Type.String())),
      prompt: Type.Optional(Type.String()),
      blank: Type.Optional(Type.Integer()),
      text: Type.Optional(Type.Union([Type.String(), Type.Null()])),
      segments: Type.Optional(Type.Array(Type.String())),
      reference: Type.Optional(Type.Union([Type.String(), Type.Null()])),
    },
    { description: "select: stem (+ options); match: prompt; fill: blank (+ text); order: segments; write: prompt + reference; speak: prompt (+ text)" },
  ),
  answer: Type.Object(
    {
      prototype: ProtoLit,
      correct: Type.Optional(Type.Array(Type.Integer())),
      key: Type.Optional(Type.String()),
      accepted: Type.Optional(Type.Array(Type.String())),
      order: Type.Optional(Type.Array(Type.Integer())),
    },
    { description: "select: correct (indexes); match: key; fill: accepted; order: order; write / speak: nothing else" },
  ),
  explanation: Type.Optional(Type.String({ description: "in Chinese: why, and where the evidence is" })),
});

const ItemsParams = Type.Object({
  expected_count: Type.Integer({ description: "copy of the number of questions required" }),
  params: Params,
  items: Type.Array(Item),
});
type ItemsT = Static<typeof ItemsParams>;

export function itemsProblems(sub: ItemsT): string[] {
  const p = paramsProblems(sub.params, sub.expected_count, "params", false);
  const proto = sub.params.prototype;
  if (sub.items.length !== sub.expected_count) p.push(`要 ${sub.expected_count} 道题，实际 ${sub.items.length} 道`);
  const usedKeys = new Set<string>();
  const usedBlanks = new Set<number>();
  sub.items.forEach((it, i) => {
    const at = `第 ${i + 1} 题`;
    const c = it.content;
    const a = it.answer;
    if (c.prototype !== proto || a.prototype !== proto) {
      p.push(`${at}：content 和 answer 的 prototype 都要是 ${proto}`);
      return;
    }
    switch (sub.params.prototype) {
      case "select": {
        const shared = sub.params.options ?? [];
        const opts = c.options ?? [];
        if (!c.stem?.trim()) p.push(`${at}：缺少 stem`);
        if (shared.length > 0 && opts.length > 0) p.push(`${at}：这组用共用选项，题目不要再带 options`);
        if (shared.length === 0 && (opts.length < 2 || opts.length > 8 || !distinct(opts))) p.push(`${at}：要 2–8 个不重复的 options`);
        const n = shared.length > 0 ? shared.length : opts.length;
        const correct = a.correct ?? [];
        if (correct.length === 0 || correct.some(x => x < 0 || x >= n)) p.push(`${at}：correct 要是选项的下标（从 0 开始）`);
        if (!sub.params.multi && correct.length !== 1) p.push(`${at}：单选题只能有一个正确答案`);
        break;
      }
      case "match": {
        const keys = (sub.params.bank ?? []).map(b => b.key.trim().toLowerCase());
        const key = a.key?.trim().toLowerCase() ?? "";
        if (!c.prompt?.trim()) p.push(`${at}：缺少 prompt`);
        if (!keys.includes(key)) p.push(`${at}：答案 key 不在选项池里`);
        else if (!sub.params.reuse) {
          if (usedKeys.has(key)) p.push(`${at}：选项不能重复使用，key「${a.key}」已经用过`);
          usedKeys.add(key);
        }
        break;
      }
      case "fill": {
        const layout = sub.params.layout;
        if (c.blank == null) p.push(`${at}：缺少 blank`);
        else {
          if (usedBlanks.has(c.blank)) p.push(`${at}：blank 编号重复`);
          usedBlanks.add(c.blank);
          if (layout) {
            if (c.text) p.push(`${at}：这组有 layout，题目不要再带 text`);
          } else if (!c.text || markers(c.text).join(",") !== String(c.blank)) {
            p.push(`${at}：没有 layout 时 text 要是含 [[${c.blank}]] 的一句话（只有这一个空）`);
          }
        }
        const accepted = a.accepted ?? [];
        if (accepted.length === 0 || accepted.some(x => !x.trim())) p.push(`${at}：缺少 accepted`);
        const maxWords = sub.params.maxWords;
        if (maxWords != null && accepted.some(x => wordCount(x) > maxWords)) p.push(`${at}：答案超过了每空 ${maxWords} 个词`);
        const bank = (sub.params.bank ?? []).map(w => w.trim().toLowerCase());
        if (bank.length > 0 && accepted.some(x => !bank.includes(x.trim().toLowerCase()))) p.push(`${at}：答案要在选词池 bank 里`);
        break;
      }
      case "order": {
        const segs = c.segments ?? [];
        const order = a.order ?? [];
        if (segs.length < 2 || segs.length > 12 || !distinct(segs)) p.push(`${at}：segments 要 2–12 个且不重复`);
        const sorted = [...order].sort((x, y) => x - y);
        if (sorted.join(",") !== segs.map((_, k) => k).join(",")) p.push(`${at}：order 要包含每个片段的下标正好一次`);
        else if (order.every((x, k) => x === k)) p.push(`${at}：显示的顺序不能已经是正确顺序`);
        break;
      }
      case "write":
        if (!c.prompt?.trim()) p.push(`${at}：缺少 prompt`);
        break;
      case "speak":
        if (!c.prompt?.trim()) p.push(`${at}：缺少 prompt`);
        if (sub.params.mode === "read_aloud") {
          if (!c.text?.trim()) p.push(`${at}：朗读题缺少 text`);
          else if (wordCount(c.text) > 40) p.push(`${at}：朗读的 text 最多 40 个词`);
        }
        break;
    }
  });
  if (sub.params.prototype === "fill" && sub.params.layout) {
    const want = Array.from({ length: sub.expected_count }, (_, i) => i + 1).join(",");
    const got = [...usedBlanks].sort((x, y) => x - y).join(",");
    if (got !== want) p.push(`各题的 blank 要正好是 1 到 ${sub.expected_count}`);
  }
  return p;
}

export const submitExamItemsTool = defineTool({
  name: "submit_exam_items",
  label: "提交一组题",
  description: "Submit ALL questions of this group in one call, together with the complete params of the group.",
  parameters: ItemsParams,
  prepareArguments: (args: unknown) => normalizeExamArgs(args) as never,
  async execute(_toolCallId, params) {
    const problems = itemsProblems(params);
    if (problems.length > 0) fail(problems);
    return { content: [{ type: "text", text: "Accepted." }], details: params, terminate: true };
  },
});

// ==================== submit_exam_grade ====================

const ExamGradeParams = Type.Object({
  grades: Type.Array(
    Type.Object({
      index: Type.Integer({ description: "the answer number from the user message, starting at 1" }),
      criteria: Type.Array(Type.Object({ name: Type.String(), score: Type.Number() }), { description: "one score per criterion, in the given order" }),
      comment: Type.String(),
      suggestion: Type.Optional(Type.String()),
    }),
  ),
});

export const submitExamGradeTool = defineTool({
  name: "submit_exam_grade",
  label: "提交评分",
  description: "Submit the criterion scores and comments for ALL answers in one call.",
  parameters: ExamGradeParams,
  prepareArguments: (args: unknown) => normalizeExamArgs(args) as never,
  async execute(_toolCallId, params) {
    const p: string[] = [];
    if (params.grades.length === 0) p.push("grades 为空");
    params.grades.forEach(g => {
      if (g.criteria.length === 0) p.push(`第 ${g.index} 题缺少 criteria`);
      if (g.criteria.some(c => !(c.score >= 0))) p.push(`第 ${g.index} 题的分数不能为负`);
      if (!g.comment.trim()) p.push(`第 ${g.index} 题缺少 comment`);
    });
    if (p.length > 0) fail(p);
    return { content: [{ type: "text", text: "Accepted." }], details: params, terminate: true };
  },
});

// ==================== submit_exam_sample ====================

const SampleParams = Type.Object({
  structure: Type.String({ description: "Markdown: the structure of the paper, in order" }),
  examStyle: Type.Optional(Type.String({ description: "what exam this looks like; empty when unknown" })),
  skills: Type.Array(Type.String({ description: "reading / listening / writing / speaking / language" })),
});

export const submitExamSampleTool = defineTool({
  name: "submit_exam_sample",
  label: "提交样卷分析",
  description: "Submit the analysed structure of the uploaded paper in one call.",
  parameters: SampleParams,
  prepareArguments: (args: unknown) => normalizeExamArgs(args) as never,
  async execute(_toolCallId, params) {
    const p: string[] = [];
    if (params.structure.trim().length < 40) p.push("structure 太短，要写清楚各部分与题型");
    if (params.structure.length > 8000) p.push("structure 最多 8000 字");
    if (params.skills.some(s => !SKILLS.includes(s as (typeof SKILLS)[number]))) p.push("skills 只能是 reading / listening / writing / speaking / language");
    if (p.length > 0) fail(p);
    return { content: [{ type: "text", text: "Accepted." }], details: params, terminate: true };
  },
});

export const EXAM_TOOLS = [submitExamPlanTool, submitExamPassageTool, submitExamItemsTool, submitExamGradeTool, submitExamSampleTool];
