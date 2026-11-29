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

/** 评分维度：1–6 个，有名字、不重名，每个满分大于 0（与 Rust exam::validate 一致） */
function rubricProblems(rubric: { criteria: { name: string; max: number }[] }, at: string): string[] {
  const p: string[] = [];
  const criteria = rubric.criteria;
  if (criteria.length < 1 || criteria.length > 6) p.push(`${at}：评分维度要 1–6 个`);
  if (criteria.some(c => !c.name.trim())) p.push(`${at}：评分维度缺少 name`);
  else if (!distinct(criteria.map(c => c.name))) p.push(`${at}：评分维度的 name 不能重复`);
  if (criteria.some(c => !(c.max > 0))) p.push(`${at}：每个评分维度的满分要大于 0`);
  return p;
}

/** 题组参数本身（规划与出题共用） */
export function paramsProblems(params: ParamsT, count: number, at: string, planning: boolean): string[] {
  const p: string[] = [];
  switch (params.prototype) {
    case "select": {
      const options = params.options ?? [];
      if (options.length > 0 && (options.length < 2 || options.length > 8 || !distinct(options) || options.some(o => !o.trim()))) p.push(`${at}：共用选项要 2–8 个，不能为空或重复`);
      break;
    }
    case "match": {
      const bank = params.bank ?? [];
      if (!planning && bank.length < 2) p.push(`${at}：选项池 bank 至少 2 个选项`);
      if (bank.length > 26) p.push(`${at}：选项池最多 26 个`);
      if (bank.some(b => !b.key.trim() || !b.text.trim())) p.push(`${at}：选项池的选项缺少 key 或 text`);
      if (bank.length > 0 && !distinct(bank.map(b => b.key))) p.push(`${at}：选项池的 key 重复`);
      if (bank.length > 0 && !params.reuse && count > bank.length) p.push(`${at}：选项不能重复使用时，条目不能比选项多`);
      break;
    }
    case "fill": {
      if (params.maxWords != null && (params.maxWords < 1 || params.maxWords > 10)) p.push(`${at}：maxWords 要在 1–10 之间`);
      const bank = params.bank ?? [];
      if (bank.length > 0 && (bank.length < 2 || bank.length > 40 || !distinct(bank) || bank.some(w => !w.trim()))) p.push(`${at}：选词池要 2–40 个不重复的词`);
      if (params.layout) {
        const m = markers(params.layout).sort((a, b) => a - b);
        const want = Array.from({ length: count }, (_, i) => i + 1);
        if (m.join(",") !== want.join(",")) p.push(`${at}：版式里的空位要正好是 [[1]] 到 [[${count}]]，每个出现一次（现在是 ${m.join(", ") || "没有"}）`);
      }
      break;
    }
    case "write":
      p.push(...rubricProblems(params.rubric, at));
      if (params.minWords != null && params.maxWords != null && params.minWords > params.maxWords) p.push(`${at}：minWords 不能大于 maxWords`);
      if (params.maxWords != null && (params.maxWords < 1 || params.maxWords > 3000)) p.push(`${at}：maxWords 要在 1–3000 之间`);
      break;
    case "speak":
      if (params.speakSec < 5 || params.speakSec > 600) p.push(`${at}：speakSec 要在 5–600 之间`);
      if (params.mode === "read_aloud" && params.speakSec > 30) p.push(`${at}：朗读题 speakSec 最多 30`);
      if (params.prepSec != null && params.prepSec > 600) p.push(`${at}：prepSec 最多 600`);
      if (params.rubric) p.push(...rubricProblems(params.rubric, at));
      else if (params.mode === "respond") p.push(`${at}：回答题要有评分维度 rubric`);
      break;
  }
  return p;
}

/** 与 Rust exam::validate 的上限一致 */
const MAX_SECTIONS = 12;
const MAX_GROUPS_PER_SECTION = 20;
const MAX_POINTS = 100;
const MAX_TYPE_NAME_CHARS = 60;
const MAX_TABLE_STEPS = 40;
const MAX_PLAYS = 5;
const MIN_TIME_LIMIT_SEC = 60;
const MAX_TIME_LIMIT_SEC = 4 * 3600;

export function planProblems(plan: PlanT): string[] {
  const p: string[] = [];
  if (!plan.understanding.trim()) p.push("缺少 understanding（你对这场考试的理解）");
  if (plan.sections.length === 0) p.push("至少要有一个部分");
  if (plan.sections.length > MAX_SECTIONS) p.push(`最多 ${MAX_SECTIONS} 个部分（现在 ${plan.sections.length} 个）`);
  const briefs = new Map<string, string>();
  plan.sections.forEach((s, i) => {
    const sat = `第 ${i + 1} 部分「${s.title}」`;
    if (!s.title.trim()) p.push(`第 ${i + 1} 部分缺少 title`);
    if (s.timeLimitSec != null && (s.timeLimitSec < MIN_TIME_LIMIT_SEC || s.timeLimitSec > MAX_TIME_LIMIT_SEC)) {
      p.push(`${sat}：timeLimitSec 要在 ${MIN_TIME_LIMIT_SEC}–${MAX_TIME_LIMIT_SEC} 秒之间（1 分钟到 4 小时）`);
    }
    if (s.groups.length === 0) p.push(`${sat}：至少要有一组题`);
    if (s.groups.length > MAX_GROUPS_PER_SECTION) p.push(`${sat}：最多 ${MAX_GROUPS_PER_SECTION} 组题`);
    if (s.conversion?.kind === "linear" && !(s.conversion.max > 0)) p.push(`${sat}：conversion 的 max 要大于 0`);
    if (s.conversion?.kind === "table") {
      const steps = s.conversion.steps;
      if (steps.length === 0 || steps.length > MAX_TABLE_STEPS) p.push(`${sat}：换算表要有 1–${MAX_TABLE_STEPS} 档`);
      else {
        if (steps.some(st => !(st.min >= 0 && st.min <= 1))) p.push(`${sat}：换算表的 min 是得分率，要在 0 到 1 之间`);
        if (steps[steps.length - 1].min !== 0) p.push(`${sat}：换算表最后一档的 min 要是 0`);
        if (steps.some((st, k) => k > 0 && st.min >= steps[k - 1].min)) p.push(`${sat}：换算表的 min 要从高到低、不能重复`);
        if (steps.some((st, k) => k > 0 && st.value > steps[k - 1].value)) p.push(`${sat}：换算表的 value 不能随 min 降低而变高`);
      }
    }
    s.groups.forEach((g, j) => {
      const at = `${sat}第 ${j + 1} 组「${g.typeName}」`;
      if (!g.typeName.trim()) p.push(`${at}：缺少 typeName`);
      else if ([...g.typeName.trim()].length > MAX_TYPE_NAME_CHARS) p.push(`${at}：typeName 最多 ${MAX_TYPE_NAME_CHARS} 个字，写题型的短名称`);
      if (g.count < 1 || g.count > 60) p.push(`${at}：count 要在 1–60 之间`);
      if (!(g.points > 0) || g.points > MAX_POINTS) p.push(`${at}：points 要大于 0、不超过 ${MAX_POINTS}`);
      if (!PROTOTYPES.includes(g.params.prototype)) p.push(`${at}：未知的原型`);
      if ((s.skill === "speaking") !== (g.params.prototype === "speak")) p.push(`${at}：口头作答只能放在口语部分，口语部分也只能是口头作答`);
      if (g.plays != null) {
        if (s.skill !== "listening") p.push(`${at}：plays 只用于听力部分`);
        else if (g.plays < 1 || g.plays > MAX_PLAYS) p.push(`${at}：plays 要在 1–${MAX_PLAYS} 之间`);
      }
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
  if (plan.scale) {
    if (!plan.scale.label.trim()) p.push("scale 缺少 label（参考分的名字）");
    const agg = plan.scale.aggregate;
    if (agg.kind === "average") {
      if (agg.roundTo != null && !(agg.roundTo > 0)) p.push("scale 的 roundTo（取整单位）要大于 0");
      if (plan.sections.some(s => !s.conversion)) p.push("scale 取平均时每个部分都要有 conversion");
    }
    if (agg.kind === "linear" && !(agg.max > 0)) p.push("scale 的 max 要大于 0");
  }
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

type Obj = Record<string, unknown>;
const isObj = (v: unknown): v is Obj => !!v && typeof v === "object" && !Array.isArray(v);
/** 有值的键（null、空数组不算） */
const presentKeys = (o: Obj) => Object.keys(o).filter(k => o[k] != null && !(Array.isArray(o[k]) && (o[k] as unknown[]).length === 0));

/** 题组参数里只属于某一种原型的字段 → 那种原型；看不出来返回 undefined */
export function inferParamsPrototype(params: Obj): string | undefined {
  const keys = presentKeys(params);
  const has = (k: string) => keys.includes(k);
  if (has("mode") || has("speakSec") || has("prepSec")) return "speak";
  if (has("rubric")) return "write";
  if (has("layout")) return "fill";
  if (has("bank")) return (params.bank as unknown[]).every(isObj) ? "match" : "fill";
  if (has("reuse")) return "match";
  if (has("maxWords")) return "fill";
  if (has("options") || has("multi")) return "select";
  return undefined;
}

/** 一道题的内容字段能不能算这种原型 */
const CONTENT_FITS: Record<string, (c: Obj) => boolean> = {
  select: c => c.stem != null,
  match: c => c.prompt != null && c.reference == null && c.text == null,
  fill: c => c.blank != null,
  order: c => Array.isArray(c.segments),
  write: c => c.prompt != null && c.stem == null,
  speak: c => c.prompt != null && c.stem == null,
};

/**
 * 原型名写错了的整理（照原卷录入的两个工具用）：有的模型写对了某种原型的字段，`prototype` 却总写成联合类型里的第一种（select），
 * 校验退回十几次也改不过来。字段明确属于另一种原型时按字段改：题组参数先改，小题的 content / answer 跟着题组改（内容字段要对得上）。
 * 看不出来的不动，照样交给校验
 */
export function fixPrototypeNames(args: unknown): unknown {
  if (!isObj(args)) return args;
  const fixGroup = (g: Obj) => {
    const params = g.params;
    if (!isObj(params)) return;
    const inferred = inferParamsPrototype(params);
    if (inferred && inferred !== params.prototype) params.prototype = inferred;
    const proto = String(params.prototype);
    if (!Array.isArray(g.items)) return;
    for (const it of g.items) {
      if (!isObj(it) || !isObj(it.content)) continue;
      const fits = CONTENT_FITS[proto];
      if (it.content.prototype !== proto && fits?.(it.content)) {
        it.content.prototype = proto;
        if (isObj(it.answer)) it.answer.prototype = proto;
      }
    }
  };
  fixGroup(args);
  if (Array.isArray(args.sections)) for (const s of args.sections) if (isObj(s) && Array.isArray(s.groups)) for (const g of s.groups) if (isObj(g)) fixGroup(g);
  return args;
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
  expected_count: Type.Integer({ description: "copy of the number of answers to grade, given in the user message" }),
  grades: Type.Array(
    Type.Object({
      index: Type.Integer({ description: "the answer number from the user message, starting at 1" }),
      criteria: Type.Array(Type.Object({ name: Type.String(), score: Type.Number() }), { description: "one score per criterion, in the given order" }),
      comment: Type.String(),
      suggestion: Type.Optional(Type.String()),
    }),
  ),
});

type GradeT = Static<typeof ExamGradeParams>;

/** 评分：题号正好覆盖 1..expected_count、不重复，每题有分数和评语 */
export function gradeProblems(sub: GradeT): string[] {
  const p: string[] = [];
  const n = sub.expected_count;
  if (!(n >= 1)) p.push("expected_count 要照抄用户消息里要评的答案数");
  if (sub.grades.length === 0) p.push("grades 为空");
  const seen = new Set<number>();
  sub.grades.forEach(g => {
    if (seen.has(g.index)) p.push(`第 ${g.index} 题评了不止一次，每题只交一条`);
    seen.add(g.index);
    if (n >= 1 && (g.index < 1 || g.index > n)) p.push(`没有第 ${g.index} 题：index 要在 1–${n} 之间`);
    if (g.criteria.length === 0) p.push(`第 ${g.index} 题缺少 criteria`);
    if (g.criteria.some(c => !(c.score >= 0))) p.push(`第 ${g.index} 题的分数不能为负`);
    if (!g.comment.trim()) p.push(`第 ${g.index} 题缺少 comment`);
  });
  if (n >= 1) {
    const missing = Array.from({ length: n }, (_, i) => i + 1).filter(i => !seen.has(i));
    if (missing.length > 0) p.push(`漏评了第 ${missing.join("、")} 题：要评全部 ${n} 题`);
  }
  return p;
}

export const submitExamGradeTool = defineTool({
  name: "submit_exam_grade",
  label: "提交评分",
  description: "Submit the criterion scores and comments for ALL answers in one call.",
  parameters: ExamGradeParams,
  prepareArguments: (args: unknown) => normalizeExamArgs(args) as never,
  async execute(_toolCallId, params) {
    const p = gradeProblems(params);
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

// ==================== 照原卷录入（D91） ====================
// 第一遍 submit_exam_layout：整份原卷的版面（部分、题组、题数、在哪几页、答案页、没录的部分）；
// 第二遍 submit_exam_group_copy：一组题照原卷抄下来（原题号、题干、选项、答案与来源、插图、文章或听力原文）。

const Rect = Type.Array(Type.Number({ minimum: 0, maximum: 1 }), {
  minItems: 4,
  maxItems: 4,
  description: "[x0, y0, x1, y1] as fractions of the page width / height (0 = left / top, 1 = right / bottom)",
});
const FigureSchema = Type.Object({
  page: Type.Integer({ minimum: 1, description: "page number (p003.png is page 3)" }),
  rect: Rect,
});

const LayoutGroup = Type.Object({
  typeName: Type.String({ description: "short name of this question type as the paper calls it (e.g. 单项选择 / Choose the best answer)" }),
  instructions: Type.String({ description: "the instructions printed for this group, copied exactly (Chinese and English as printed); empty if none" }),
  params: Params,
  count: Type.Integer({ description: "how many questions (blanks for fill-in) this group has on the paper" }),
  points: Type.Optional(Type.Union([Type.Number(), Type.Null()], { description: "points per question if printed; null if the paper does not say" })),
  pages: Type.Array(Type.Integer({ minimum: 1 }), { description: "pages where this group is printed" }),
  labels: Type.Optional(Type.String({ description: "the question numbers as printed, e.g. 1-4 or 21-25" })),
  material: Type.Union([Type.Literal("none"), Type.Literal("passage"), Type.Literal("script")], {
    description: "passage: a reading text printed with this group; script: listening (the transcript to read aloud); none: no separate text",
  }),
  materialKey: Type.Optional(Type.String({ description: "the same key for groups that share one passage or listening script" })),
  scriptPages: Type.Optional(Type.Array(Type.Integer({ minimum: 1 }), { description: "listening: pages where the transcript is printed; empty if the paper has none" })),
  plays: Type.Optional(Type.Union([Type.Integer(), Type.Null()], { description: "listening: times the recording is played, if printed" })),
});

const LayoutSection = Type.Object({
  skill: SkillLit,
  title: Type.String({ description: "section heading copied as printed" }),
  instructions: Type.Optional(Type.String({ description: "the section's own printed instructions (one or two sentences), copied exactly; null if none. Never put study notes, word tables or grammar summaries here — they are not part of the exam" })),
  handout: Type.Optional(Type.Boolean({ description: "true only if the text in instructions is a handout (word list, grammar summary, study notes) rather than how to answer this section; it is then left out. false or omitted otherwise" })),
  timeLimitSec: Type.Optional(Type.Union([Type.Integer(), Type.Null()], { description: "only if a time is printed for this section" })),
  groups: Type.Array(LayoutGroup),
});

const LayoutParams = Type.Object({
  title: Type.String({ description: "the paper's title as printed (or a short description if it has none)" }),
  sections: Type.Array(LayoutSection),
  answerPages: Type.Array(Type.Integer({ minimum: 1 }), { description: "pages with the answer key; empty if the paper has none" }),
  skipped: Type.Array(
    Type.Object({ what: Type.String({ description: "which questions, e.g. 第 10 题 / Part E" }), why: Type.String({ description: "why it cannot be answered on a computer, e.g. 要涂色" }) }),
    { description: "questions that cannot be done on a computer and were left out; empty if none" },
  ),
  note: Type.Optional(Type.String({ description: "for the learner, in Chinese, one or two sentences: anything unclear about the whole paper; empty if nothing" })),
});
type LayoutT = Static<typeof LayoutParams>;

/** 每种原型能写的参数（照原卷录入时模型常把别的原型的参数混进来，比如 prototype 写 select、却带着 bank / rubric） */
const PARAM_KEYS: Record<string, string[]> = {
  select: ["options", "multi", "partial"],
  match: ["bank", "reuse"],
  fill: ["layout", "bank", "maxWords"],
  order: ["partial"],
  write: ["rubric", "minWords", "maxWords"],
  speak: ["mode", "rubric", "prepSec", "speakSec"],
};

/** params 里有别的原型才有的参数（值为空的不算） */
export function paramsShapeProblems(params: Record<string, unknown>, at: string): string[] {
  const proto = String(params.prototype);
  const allowed = PARAM_KEYS[proto];
  if (!allowed) return [];
  const extra = Object.keys(params).filter(k => k !== "prototype" && !allowed.includes(k) && params[k] != null && !(Array.isArray(params[k]) && (params[k] as unknown[]).length === 0));
  if (extra.length === 0) return [];
  const owners = [...new Set(extra.flatMap(k => Object.entries(PARAM_KEYS).filter(([, keys]) => keys.includes(k)).map(([p]) => p)))];
  return [`${at}：params.prototype 是 ${proto}，却写了 ${extra.join(" / ")}（这是 ${owners.join(" / ")} 的参数）。先想清楚学生在电脑上怎么作答，再只写那种原型的参数（选词填空用 fill + bank，写作用 write + rubric）`];
}

/** 部分标题里看得出考什么时的技能（只认一种，标题同时提到几种技能时不查） */
const SKILL_WORDS: [string, RegExp][] = [
  ["language", /vocabulary|grammar|词汇|语法|单词|词语|language/i],
  ["writing", /writing|写作|作文|书面表达/i],
  ["listening", /listening|听力/i],
  ["speaking", /speaking|口语|朗读/i],
  ["reading", /reading|阅读/i],
];

export function layoutProblems(layout: LayoutT): string[] {
  const p: string[] = [];
  if (!layout.title.trim()) p.push("缺少 title");
  if (layout.sections.length === 0) p.push("至少要有一个部分；原卷没有能在电脑上作答的题时，把它们都写进 skipped，并在 note 里说明");
  const keys = new Map<string, string>();
  layout.sections.forEach((s, i) => {
    const sat = `第 ${i + 1} 部分「${s.title}」`;
    if (!s.title.trim()) p.push(`第 ${i + 1} 部分缺少 title`);
    if (s.groups.length === 0) p.push(`${sat}：至少要有一组题`);
    const named = SKILL_WORDS.filter(([, re]) => re.test(s.title)).map(([skill]) => skill);
    if (named.length === 1 && named[0] !== s.skill) p.push(`${sat}：标题看得出这部分考 ${named[0]}，skill 却写了 ${s.skill}`);
    s.groups.forEach((g, j) => {
      const at = `${sat}第 ${j + 1} 组「${g.typeName}」`;
      p.push(...paramsShapeProblems(g.params as Record<string, unknown>, at));
      if (g.material === "none" && g.materialKey?.trim()) p.push(`${at}：写了 materialKey，material 却是 none；题目前面印着文章的，material 要写 passage`);
      if (!g.typeName.trim()) p.push(`${at}：缺少 typeName`);
      if (g.count < 1 || g.count > 60) p.push(`${at}：count 要在 1–60 之间`);
      if (g.points != null && !(g.points > 0)) p.push(`${at}：points 要大于 0（没印分值时写 null）`);
      if (g.pages.length === 0) p.push(`${at}：pages 至少写一页`);
      if ((s.skill === "speaking") !== (g.params.prototype === "speak")) p.push(`${at}：口头作答只能放在口语部分，口语部分也只能是口头作答`);
      if (s.skill === "writing" && (g.params.prototype === "select" || g.params.prototype === "match")) p.push(`${at}：写作部分的题要学生自己写，按 write 作答（params 写 rubric）`);
      if (s.skill === "listening" && g.material !== "script") p.push(`${at}：听力题组的 material 要是 script`);
      if (s.skill !== "listening" && g.material === "script") p.push(`${at}：script 只用于听力部分`);
      if (g.plays != null && s.skill !== "listening") p.push(`${at}：plays 只用于听力部分`);
      const key = g.materialKey?.trim();
      if (key) {
        const kind = keys.get(key);
        if (kind && kind !== g.material) p.push(`${at}：共用 materialKey「${key}」的题组 material 要一样`);
        keys.set(key, g.material);
      }
      p.push(...paramsProblems(g.params, g.count, at, true));
    });
  });
  return p;
}

export const submitExamLayoutTool = defineTool({
  name: "submit_exam_layout",
  label: "提交原卷版面",
  description: "Submit the layout of the whole original paper (sections, question groups, counts, pages, answer pages, left-out parts) in one call.",
  parameters: LayoutParams,
  prepareArguments: (args: unknown) => fixPrototypeNames(normalizeExamArgs(args)) as never,
  async execute(_toolCallId, params) {
    const problems = layoutProblems(params);
    if (problems.length > 0) fail(problems);
    return { content: [{ type: "text", text: "Accepted." }], details: params, terminate: true };
  },
});

const CopiedItem = Type.Object({
  label: Type.String({ description: "the question number exactly as printed, e.g. 5 / (3) / Q12" }),
  content: Item.properties.content,
  answer: Item.properties.answer,
  answerFrom: Type.Union([Type.Literal("paper"), Type.Literal("ai")], { description: "paper: taken from the answer key / printed answer; ai: the paper has no answer for it and you worked it out" }),
  explanation: Type.Optional(Type.String({ description: "only if the paper prints an explanation; otherwise omit" })),
  doubt: Type.Optional(Type.String({ description: "in Chinese, when part of this question is hard to read or you are unsure, e.g. 选项 C 看不清：nature / natural; omit when sure" })),
  figure: Type.Optional(FigureSchema),
});

const GroupCopyParams = Type.Object({
  expected_count: Type.Integer({ description: "the number of questions you copied (normally the count given in the message)" }),
  countNote: Type.Optional(Type.String({ description: "only if the paper really has a different number of questions than the message says: explain in Chinese" })),
  prototypeNote: Type.Optional(Type.String({ description: "only if you used a different prototype than the draft because the draft does not fit how the question is answered (e.g. a writing task drafted as select): explain in Chinese" })),
  params: Params,
  items: Type.Array(CopiedItem),
  material: Type.Optional(
    Type.Union([
      Type.Object({
        title: Type.String({ description: "the passage title as printed, or a short description" }),
        sentences: Type.Array(
          Type.Object({
            en: Type.String({ description: "one sentence copied exactly as printed; join wrapped lines" }),
            paragraph: Type.Optional(Type.Boolean({ description: "true for the first sentence of a new paragraph" })),
          }),
        ),
      }),
      Type.Null(),
    ], { description: "the reading passage or listening transcript, when the message asks you to copy it; otherwise omit" }),
  ),
  figures: Type.Optional(Type.Array(FigureSchema, { description: "pictures that belong to the whole group (not to one question)" })),
  rubricFrom: Type.Optional(Type.Union([Type.Literal("paper"), Type.Literal("ai")], { description: "write / speak: whether the scoring criteria are printed on the paper or written by you" })),
});
type GroupCopyT = Static<typeof GroupCopyParams>;

const rectOk = (r: number[]) => r.length === 4 && r.every(x => x >= 0 && x <= 1) && r[0] < r[2] && r[1] < r[3];

export function groupCopyProblems(sub: GroupCopyT): string[] {
  const p = paramsShapeProblems(sub.params as Record<string, unknown>, "params");
  // 回归（真实模型试跑）：草稿把写作题标成了 select，模型写了写作的参数却不敢改原型，连续退回 12 次
  const keys = Object.keys(sub.params).filter(k => (sub.params as Record<string, unknown>)[k] != null);
  if (p.length > 0 && sub.params.prototype !== "write" && keys.includes("rubric") && !keys.includes("mode")) {
    p.push("这组看起来是写作题：把 params.prototype 改成 write，每题写 prompt（照抄题目），answer 写 { prototype: write }，并在 prototypeNote 里说明草稿的原型不对。不要编选项");
  }
  p.push(...itemsProblems({ expected_count: sub.expected_count, params: sub.params, items: sub.items }));
  const labels = sub.items.map(it => it.label.trim());
  if (labels.some(l => !l)) p.push("每道题都要写 label（原卷上的题号）");
  else if (!distinct(labels)) p.push("label（原卷题号）重复");
  sub.items.forEach((it, i) => {
    if (it.figure && !rectOk(it.figure.rect)) p.push(`第 ${i + 1} 题：figure.rect 要是 [x0, y0, x1, y1]，0–1 之间且 x0 < x1、y0 < y1`);
  });
  (sub.figures ?? []).forEach((f, i) => {
    if (!rectOk(f.rect)) p.push(`figures 第 ${i + 1} 个：rect 要是 [x0, y0, x1, y1]，0–1 之间且 x0 < x1、y0 < y1`);
  });
  if (sub.material) {
    if (!sub.material.title.trim()) p.push("material 缺少 title");
    if (sub.material.sentences.length === 0 || sub.material.sentences.some(s => !s.en.trim())) p.push("material 的句子不能为空");
  }
  return p;
}

export const submitExamGroupCopyTool = defineTool({
  name: "submit_exam_group_copy",
  label: "提交照抄的一组题",
  description: "Submit ALL questions of this group copied from the original paper in one call, with the complete params and, when asked, the passage or listening transcript.",
  parameters: GroupCopyParams,
  prepareArguments: (args: unknown) => fixPrototypeNames(normalizeExamArgs(args)) as never,
  async execute(_toolCallId, params) {
    const problems = groupCopyProblems(params);
    if (problems.length > 0) fail(problems);
    return { content: [{ type: "text", text: "Accepted." }], details: params, terminate: true };
  },
});

// 照原卷录入的核对：对照原卷逐项核对刚录好的一组。全对交 ok；有不对的交 fixed + 改了什么 + 改好的整组（同照抄的格式与校验）
const GroupCheckParams = Type.Object({
  verdict: Type.Union([Type.Literal("ok"), Type.Literal("fixed")], { description: "ok: everything matches the original paper; fixed: you found and corrected mistakes" }),
  fixes: Type.Optional(Type.Array(Type.String(), { description: "fixed only: what you corrected, one short Chinese sentence each (e.g. 「第 5 题选项 C 抄成了 natrual，改为 natural」)" })),
  copy: Type.Optional(GroupCopyParams),
});
type GroupCheckT = Static<typeof GroupCheckParams>;

export function groupCheckProblems(sub: GroupCheckT): string[] {
  if (sub.verdict === "ok") return sub.copy ? ["全都对时不要写 copy；有改动时 verdict 写 fixed"] : [];
  const p: string[] = [];
  if (!sub.fixes || sub.fixes.filter(f => f.trim()).length === 0) p.push("verdict 是 fixed 时，fixes 里写清改了什么");
  if (!sub.copy) p.push("verdict 是 fixed 时，copy 写改好后的整组完整内容");
  else p.push(...groupCopyProblems(sub.copy).map(x => `copy：${x}`));
  return p;
}

export const submitExamGroupCheckTool = defineTool({
  name: "submit_exam_group_check",
  label: "提交核对结果",
  description: "Submit the result of checking one transcribed group against the original paper: ok, or fixed with what you corrected and the complete corrected group.",
  parameters: GroupCheckParams,
  prepareArguments: (args: unknown) => {
    const a = normalizeExamArgs(args) as Record<string, unknown>;
    if (a && typeof a === "object" && a.copy) a.copy = fixPrototypeNames(a.copy);
    return a as never;
  },
  async execute(_toolCallId, params) {
    const problems = groupCheckProblems(params);
    if (problems.length > 0) fail(problems);
    return { content: [{ type: "text", text: "Accepted." }], details: params, terminate: true };
  },
});

export const EXAM_TOOLS = [
  submitExamPlanTool,
  submitExamPassageTool,
  submitExamItemsTool,
  submitExamGradeTool,
  submitExamSampleTool,
  submitExamLayoutTool,
  submitExamGroupCopyTool,
  submitExamGroupCheckTool,
];
