/**
 * 试卷详情的纯函数：题目与答案的显示文字、题组 / 计划 / 作答的状态文案、成绩趋势。
 * 被 node --test 直接运行：值导入用相对路径，`@/` 只用于类型导入。
 */
import type {
  BankOption,
  ExamAttemptBrief,
  ExamAttemptStatus,
  ExamGroupDetail,
  ExamGroupStatus,
  ExamItem,
  GroupParams,
  PlanExamStatus,
  PlanExamTask,
} from '@/types/exam';

/** 题组的出题状态 */
export const GROUP_STATUS: Record<ExamGroupStatus, { label: string; className: string }> = {
  pending: { label: '待出题', className: 'bg-secondary text-muted-foreground' },
  ready: { label: '已出题', className: 'bg-success-soft text-success' },
  failed: { label: '出题失败', className: 'bg-destructive/10 text-destructive' },
};

/** 照原卷录入的试卷里题组的状态（说「录」不说「出题」） */
export const TRANSCRIBED_GROUP_STATUS: Record<ExamGroupStatus, { label: string; className: string }> = {
  pending: { label: '待录入', className: GROUP_STATUS.pending.className },
  ready: { label: '已录入', className: GROUP_STATUS.ready.className },
  failed: { label: '录入失败', className: GROUP_STATUS.failed.className },
};

/** 计划里一场模拟考试的状态 */
export const PLAN_EXAM_STATUS: Record<PlanExamStatus, { label: string; className: string }> = {
  completed: { label: '已考', className: 'bg-success-soft text-success' },
  due: { label: '今天', className: 'bg-accent text-accent-foreground' },
  overdue: { label: '已逾期', className: 'bg-warning-soft text-warning' },
  upcoming: { label: '未到日期', className: 'bg-secondary text-muted-foreground' },
};

/** 一次作答的状态 */
export const ATTEMPT_STATUS: Record<ExamAttemptStatus, string> = {
  in_progress: '未交卷',
  submitted: '评分中',
  graded: '已出成绩',
};

/** 能放模拟考试的计划状态（没结束的） */
export const OPEN_PLAN_STATUSES = ['Draft', 'Pending', 'Active', 'Paused'] as const;

/** 计划状态是否还能放进模拟考试 */
export const isOpenPlanStatus = (status: string): boolean => (OPEN_PLAN_STATUSES as readonly string[]).includes(status);

/** 计划里的这场现在能不能考：计划待开始 / 进行中、试卷出好题、日期到了（今天或过期） */
export function canTakePlanExam(task: Pick<PlanExamTask, 'planStatus' | 'examStatus' | 'status'>): boolean {
  return (task.planStatus === 'Active' || task.planStatus === 'Pending') && task.examStatus === 'ready' && (task.status === 'due' || task.status === 'overdue');
}

/** 选项的字母编号：0 → A */
export const optionLetter = (index: number): string => (index >= 0 && index < 26 ? String.fromCharCode(65 + index) : String(index + 1));

/** 分数去掉多余的小数：12、12.5 */
export function formatPoints(value: number): string {
  return Number.isInteger(value) ? String(value) : String(Math.round(value * 100) / 100);
}

/** 题组的分值：「10 题 × 1 分」（填空说「空」） */
export function groupScoreText(group: Pick<ExamGroupDetail, 'count' | 'points' | 'params'>): string {
  const unit = group.params.prototype === 'fill' ? '空' : '题';
  return `${group.count} ${unit} × ${formatPoints(group.points)} 分`;
}

/** 选择题的选项：本题自带的优先，没有就用题组共用的 */
export function selectOptions(params: GroupParams, item: ExamItem): string[] {
  if (item.content.prototype !== 'select') return [];
  if (item.content.options.length > 0) return item.content.options;
  return params.prototype === 'select' ? params.options : [];
}

/** 一道题的题面（只读显示用） */
export function itemPromptText(item: ExamItem): string {
  const c = item.content;
  switch (c.prototype) {
    case 'select':
      return c.stem;
    case 'match':
      return c.prompt;
    case 'fill':
      return c.text ?? `第 ${c.blank} 空`;
    case 'order':
      return c.segments.map((s, i) => `${optionLetter(i)}. ${s}`).join('  ');
    case 'write':
      return c.prompt;
    case 'speak':
      return c.text ? `${c.prompt}\n${c.text}` : c.prompt;
  }
}

/** 一道题的标准答案（只读显示用）；写作 / 口语没有标准答案时为空串 */
export function answerText(params: GroupParams, item: ExamItem): string {
  const a = item.answer;
  switch (a.prototype) {
    case 'select': {
      const options = selectOptions(params, item);
      return a.correct.map((i) => (options[i] ? `${optionLetter(i)}. ${options[i]}` : optionLetter(i))).join('；');
    }
    case 'match': {
      const option = params.prototype === 'match' ? params.bank.find((o) => o.key === a.key) : undefined;
      return option ? `${option.key}. ${option.text}` : a.key;
    }
    case 'fill':
      return a.accepted.join(' / ');
    case 'order': {
      const segments = item.content.prototype === 'order' ? item.content.segments : [];
      return a.order.map((i) => segments[i] ?? optionLetter(i)).join(' → ');
    }
    case 'write':
    case 'speak':
      return '';
  }
}

/** 出了分的作答的得分率，按时间先后；没交卷、还在评分、没有分数或满分为 0 的不算 */
export function attemptTrend(attempts: ExamAttemptBrief[]): { id: number; ratio: number; at: string }[] {
  return attempts
    .filter((a) => a.status === 'graded' && a.score !== null && a.total !== null && a.total > 0)
    .map((a) => ({ id: a.id, ratio: Math.max(0, Math.min(1, (a.score as number) / (a.total as number))), at: a.submittedAt ?? a.startedAt }))
    .sort((x, y) => x.at.localeCompare(y.at));
}

/** 正确率（%）：卷面得分 ÷ 卷面满分，四舍五入到整数；还没分数或满分为 0 为 null */
export function attemptPercent(a: Pick<ExamAttemptBrief, 'score' | 'total'>): number | null {
  if (a.score === null || a.total === null || a.total <= 0) return null;
  return Math.round(Math.max(0, Math.min(1, a.score / a.total)) * 100);
}

/** 作答的成绩：卷面得分「12 / 21 分」；没交卷为「—」，写作 / 口语还在评为「评分中」（评完才出分） */
export function attemptScoreText(a: Pick<ExamAttemptBrief, 'score' | 'total' | 'status'>): string {
  if (a.status === 'submitted') return '评分中';
  if (a.status === 'in_progress' || a.score === null || a.total === null || a.total <= 0) return '—';
  return `${formatPoints(Math.round(a.score * 10) / 10)} / ${formatPoints(a.total)} 分`;
}

/** 作答的正确率文字「57%」；还没出分为「—」 */
export function attemptPercentText(a: Pick<ExamAttemptBrief, 'score' | 'total' | 'status'>): string {
  const p = a.status === 'graded' ? attemptPercent(a) : null;
  return p === null ? '—' : `${p}%`;
}

/** 各部分得分：「听力 30/40 · 阅读 28/40」 */
export function sectionScoresText(a: Pick<ExamAttemptBrief, 'sections'>): string {
  return a.sections.map((s) => `${s.title} ${formatPoints(Math.round(s.raw * 10) / 10)}/${formatPoints(s.full)}`).join(' · ');
}

/** 日期不能早于今天（YYYY-MM-DD 可直接按字符串比较） */
export const isDateNotBefore = (date: string, today: string): boolean => /^\d{4}-\d{2}-\d{2}$/.test(date) && date >= today;

/**
 * 试卷详情卷面上的题号：小题 id → 题号。原题号优先（照原卷录入），没有的按整卷顺序从 1 编；
 * 与考试页的 `numberItems` 同一规则
 */
export function examItemNumbers(sections: { groups: { items: { id: number; source: { label: string | null } }[] }[] }[]): Map<number, string> {
  const numbers = new Map<number, string>();
  for (const s of sections)
    for (const g of s.groups)
      for (const it of g.items) {
        const label = it.source.label?.trim();
        numbers.set(it.id, label || String(numbers.size + 1));
      }
  return numbers;
}

/** 照原卷录入的题要不要核对：录入时有拿不准的地方（AI 补的答案不用逐题核对） */
export const needsCheck = (item: ExamItem) => Boolean(item.source.doubt);
/** 「a / b / c」或一行一个 → 列表（去空）：编辑题组的词库、共用选项 */
export const splitList = (text: string): string[] =>
  text
    .split(/\s*\/\s*|\n/)
    .map((s) => s.trim())
    .filter(Boolean);

/** 编辑题组的配对选项列：每行「A. 内容」（也认「A、」「A)」「A：」）；有一行写不对或一行都没有返回 null */
export function parseMatchBank(text: string): BankOption[] | null {
  const lines = text
    .split('\n')
    .map((l) => l.trim())
    .filter(Boolean);
  const bank: BankOption[] = [];
  for (const line of lines) {
    const m = /^([^\s.．、)）:：]{1,4})\s*[.．、)）:：]\s*(.+)$/.exec(line);
    if (!m) return null;
    bank.push({ key: m[1], text: m[2].trim() });
  }
  return bank.length > 0 ? bank : null;
}
/**
 * 题组在卷面上的名称：和所在部分的标题一样时不再显示（部分标题已经说了）；
 * 「部分标题（具体题型）」这样带着部分标题的，只显示具体题型
 */
export function groupHeading(sectionTitle: string, typeName: string): string {
  const section = sectionTitle.trim();
  const name = typeName.trim();
  if (!section || !name.startsWith(section)) return name;
  return name
    .slice(section.length)
    .trim()
    .replace(/^[（(]\s*(.*?)\s*[)）]$/, '$1')
    .replace(/^[·:：\-—/|]\s*/, '')
    .trim();
}

/** 部分标题旁的技能标签：标题已经写了这个技能（「阅读」「阅读理解」）时不再显示 */
export function showSkillBadge(sectionTitle: string, skillLabel: string): boolean {
  return !sectionTitle.includes(skillLabel);
}

/** 写作的字数要求：作答说明里已经写了这几个数（「25–40 个词」）时卷面不再另起一行 */
export function wordLimitStated(instructions: string, minWords: number | null | undefined, maxWords: number | null | undefined): boolean {
  const nums = [minWords, maxWords].filter((n): n is number => n != null);
  if (nums.length === 0) return false;
  const found = new Set(instructions.match(/\d+/g) ?? []);
  return nums.every((n) => found.has(String(n)));
}

/** 说明类文字：AI 没有可写时留下的占位（"null"、"无"）当作没有 */
export function noteText(text: string | null | undefined): string {
  const t = text?.trim() ?? '';
  return /^(null|none|n\/a|无|-|—)$/i.test(t) ? '' : t;
}

/**
 * 部分的说明：和这部分某一组的作答说明一样时不再显示（那组下面已经有了）；
 * 只有一组题、这组自己有作答说明时也不显示（说的是同一件事，以前出的卷两处都写了）
 */
export function sectionNote(section: { instructions?: string | null; groups: { instructions: string }[] }): string {
  const note = noteText(section.instructions);
  if (!note) return '';
  if (section.groups.length === 1 && noteText(section.groups[0].instructions)) return '';
  return section.groups.some((g) => noteText(g.instructions) === note) ? '' : note;
}