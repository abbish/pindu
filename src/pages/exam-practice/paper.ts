/**
 * 模拟考试作答页与成绩报告的纯函数：空位拆分、作答是否答过、计时换算、题号、作答 / 答案的文字摘要。
 * 不依赖 React，测试见 paper.test.ts。
 */
import type {
  ExamAttemptBrief,
  GroupParams,
  ItemAnswer,
  ItemContent,
  ItemResponse,
  PaperGroup,
  PaperPassage,
  PaperSection,
} from '../../types/exam';

/** 选项的字母编号：0 → A */
export const letter = (i: number) => String.fromCharCode(65 + i);

// ==================== 空位 ====================

export type TextPart = { kind: 'text'; text: string } | { kind: 'blank'; n: number };

const BLANK = /\[\[\s*(\d+)\s*\]\]/g;

/** 把带 `[[n]]` 的文字拆成文字与空位 */
export function splitBlanks(text: string): TextPart[] {
  const parts: TextPart[] = [];
  let last = 0;
  for (const m of text.matchAll(BLANK)) {
    const at = m.index ?? 0;
    if (at > last) parts.push({ kind: 'text', text: text.slice(last, at) });
    parts.push({ kind: 'blank', n: Number(m[1]) });
    last = at + m[0].length;
  }
  if (last < text.length) parts.push({ kind: 'text', text: text.slice(last) });
  return parts;
}

/** 版式（Markdown）里的空位换成行内代码 `⟦n⟧`：Markdown 照常渲染，渲染行内代码时再换成输入框 */
export function layoutMarkdown(layout: string): string {
  // 原卷上一句一行的照原样换行（Markdown 里单个换行会被并成一段）；表格、列表、标题行不动
  const plain = (line: string) => line.trim() !== '' && !/^\s*([|#>]|[-*+]\s|\d+[.)]\s)/.test(line);
  const lines = layout.split('\n');
  const withBreaks = lines
    .map((line, i) => (plain(line) && i + 1 < lines.length && plain(lines[i + 1]) ? `${line.trimEnd()}  ` : line))
    .join('\n');
  return withBreaks.replace(BLANK, (_, n: string) => `\`⟦${Number(n)}⟧\``);
}

/** 行内代码是不是空位（layoutMarkdown 换出来的），是就返回编号 */
export function blankOfCode(code: string): number | null {
  const m = /^⟦(\d+)⟧$/.exec(code.trim());
  return m ? Number(m[1]) : null;
}

// ==================== 作答 ====================

/** 英文词数（含连字符、撇号的算一个词） */
export function countWords(text: string): number {
  return text.match(/[A-Za-z0-9]+(?:['’-][A-Za-z0-9]+)*/g)?.length ?? 0;
}

/** 词数是否在要求范围内：short 不够 / long 超了 / ok */
export function wordLimitState(count: number, min: number | null, max: number | null): 'ok' | 'short' | 'long' {
  if (min != null && count < min) return 'short';
  if (max != null && count > max) return 'long';
  return 'ok';
}

/** 字数要求的文字：「至少 150 词」「150–200 词」「最多 50 词」；没有要求为空 */
export function wordLimitText(min: number | null, max: number | null): string {
  if (min != null && max != null) return `${min}–${max} 词`;
  if (min != null) return `至少 ${min} 词`;
  if (max != null) return `最多 ${max} 词`;
  return '';
}

/** 这道题算不算答过 */
export function isAnswered(response: ItemResponse | null | undefined): boolean {
  if (!response) return false;
  switch (response.prototype) {
    case 'select':
      return response.chosen.length > 0;
    case 'match':
      return response.key.trim() !== '';
    case 'fill':
    case 'write':
      return response.text.trim() !== '';
    case 'order':
      return response.order.length > 0;
    case 'speak':
      return Boolean(response.file);
  }
}

/** 选择题的选项：题组有共用选项时用共用的，否则用题目自己的 */
export function selectOptions(params: GroupParams, content: ItemContent): string[] {
  if (params.prototype === 'select' && params.options.length > 0) return params.options;
  return content.prototype === 'select' ? content.options : [];
}

/** 点一个选项：单选换成它（再点取消），多选加上 / 去掉（结果按下标排好） */
export function toggleChoice(chosen: number[], index: number, multi: boolean): number[] {
  if (!multi) return chosen.length === 1 && chosen[0] === index ? [] : [index];
  return chosen.includes(index) ? chosen.filter((i) => i !== index) : [...chosen, index].sort((a, b) => a - b);
}

/** 排序题的当前顺序：没作答时按显示顺序 */
export function currentOrder(response: ItemResponse | null | undefined, count: number): number[] {
  if (response?.prototype === 'order' && response.order.length === count) return response.order;
  return Array.from({ length: count }, (_, i) => i);
}

/** 把第 from 个移到 to（越界不动） */
export function moveIndex(order: number[], from: number, to: number): number[] {
  if (from < 0 || from >= order.length || to < 0 || to >= order.length || from === to) return order;
  const next = [...order];
  const [moved] = next.splice(from, 1);
  next.splice(to, 0, moved);
  return next;
}

/** 按顺序（片段下标）排出的片段 */
export function orderedSegments(segments: string[], order: number[]): string[] {
  return order.map((i) => segments[i] ?? '');
}

// ==================== 计时 ====================

/** 这一部分还剩多少毫秒；不限时为 null */
export function remainingMs(limitSec: number | null, elapsedMs: number): number | null {
  if (limitSec == null) return null;
  return Math.max(0, limitSec * 1000 - elapsedMs);
}

/** 这一部分的时间是否用完 */
export function isTimeUp(section: Pick<PaperSection, 'timeLimitSec'>, elapsedMs: number): boolean {
  return remainingMs(section.timeLimitSec, elapsedMs) === 0;
}

/** 时间到了以后去哪一部分：后面第一个还有时间的部分；没有为 null（该交卷了） */
export function nextOpenSection(sections: Pick<PaperSection, 'id' | 'timeLimitSec'>[], elapsedOf: (sectionId: number) => number, from: number): number | null {
  for (let i = from + 1; i < sections.length; i++) {
    if (!isTimeUp(sections[i], elapsedOf(sections[i].id))) return i;
  }
  return null;
}

/** 打开时从哪一部分开始：上次停在的部分；它的时间已经用完时换成第一个还有时间的部分 */
export function startSection(sections: Pick<PaperSection, 'id' | 'timeLimitSec'>[], elapsed: Record<string, number>, current: number | null): number {
  const elapsedOf = (id: number) => elapsed[String(id)] ?? 0;
  const at = Math.max(0, sections.findIndex((s) => s.id === current));
  if (!sections[at] || !isTimeUp(sections[at], elapsedOf(sections[at].id))) return at;
  const open = sections.findIndex((s) => !isTimeUp(s, elapsedOf(s.id)));
  return open >= 0 ? open : at;
}

// ==================== 试卷结构 ====================

/** 连着用同一篇材料的几组题：材料只显示一次（阅读一篇文章下面几种题型） */
export interface PassageBlock {
  passage: PaperPassage | null;
  groups: PaperGroup[];
}

export function clusterGroups(groups: PaperGroup[]): PassageBlock[] {
  const blocks: PassageBlock[] = [];
  for (const g of groups) {
    const last = blocks[blocks.length - 1];
    if (last && g.passage && last.passage?.id === g.passage.id) last.groups.push(g);
    else blocks.push({ passage: g.passage, groups: [g] });
  }
  return blocks;
}

/** 题号：小题 id → 显示的题号。照原卷录入的题用原题号（如 "5"、"(3)"），没有原题号的按整卷顺序从 1 连续编 */
export function numberItems(sections: PaperSection[]): Map<number, string> {
  const numbers = new Map<number, string>();
  for (const s of sections)
    for (const g of s.groups)
      for (const it of g.items) {
        const label = it.label?.trim();
        numbers.set(it.id, label || String(numbers.size + 1));
      }
  return numbers;
}

/** 填空题组：空位编号 → 小题 */
export function itemsByBlank<T extends { content: ItemContent }>(items: T[]): Map<number, T> {
  const map = new Map<number, T>();
  for (const it of items) if (it.content.prototype === 'fill') map.set(it.content.blank, it);
  return map;
}

// ==================== 成绩报告 ====================

/** 已交卷的作答（对比用），按交卷时间先后 */
export function completedAttempts(list: ExamAttemptBrief[]): ExamAttemptBrief[] {
  return list.filter((a) => a.status !== 'in_progress');
}

/** 分数的显示：整数不带小数，其余保留一位 */
export function formatScore(n: number): string {
  return Number.isInteger(n) ? String(n) : (Math.round(n * 10) / 10).toString();
}

/** 一道题的得分情况：full 满分 / partial 部分得分 / zero 没得分 / pending 还没评 */
export function scoreState(score: number | null | undefined, max: number | null | undefined): 'full' | 'partial' | 'zero' | 'pending' {
  if (score == null || max == null) return 'pending';
  if (score >= max) return 'full';
  return score > 0 ? 'partial' : 'zero';
}

const optionText = (options: string[], i: number) => (options[i] != null ? `${letter(i)}. ${options[i]}` : letter(i));

/** 学习者作答的文字（回看用）；没作答为空 */
export function responseText(params: GroupParams, content: ItemContent, response: ItemResponse | null | undefined): string {
  if (!response || !isAnswered(response)) return '';
  switch (response.prototype) {
    case 'select':
      return response.chosen.map((i) => optionText(selectOptions(params, content), i)).join('；');
    case 'match': {
      const option = params.prototype === 'match' ? params.bank.find((b) => b.key === response.key) : undefined;
      return option ? `${option.key}. ${option.text}` : response.key;
    }
    case 'fill':
    case 'write':
      return response.text;
    case 'order':
      return content.prototype === 'order' ? orderedSegments(content.segments, response.order).join(' → ') : '';
    case 'speak':
      return response.transcript ?? '';
  }
}

/** 标准答案的文字（回看用）；书面 / 口头作答没有标准答案，为空 */
export function answerText(params: GroupParams, content: ItemContent, answer: ItemAnswer | null | undefined): string {
  if (!answer) return '';
  switch (answer.prototype) {
    case 'select':
      return answer.correct.map((i) => optionText(selectOptions(params, content), i)).join('；');
    case 'match': {
      const option = params.prototype === 'match' ? params.bank.find((b) => b.key === answer.key) : undefined;
      return option ? `${option.key}. ${option.text}` : answer.key;
    }
    case 'fill':
      return answer.accepted.join(' / ');
    case 'order':
      return content.prototype === 'order' ? orderedSegments(content.segments, answer.order).join(' → ') : '';
    case 'write':
    case 'speak':
      return '';
  }
}
