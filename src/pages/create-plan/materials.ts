/**
 * 新建学习计划的规则（D69，纯函数）：先选练什么，再选素材。词汇本、短文、场景片段都是素材，都有自己的词；
 * 每种素材能做的练习不同（词汇本没有文章，只有单词拼读与词汇理解）。
 */
import type { PlanPassageDraft } from '../../components/PlanPassagePicker/PlanPassagePicker.tsx';
import type { PassageMode, PlanMaterialCandidates, PlanWordSources, QuestionSetSummary } from '../../types/passage.ts';
import type { Tag } from '../../types/material.ts';

/** 练什么：单词拼读 / 阅读理解 / 听力理解 / 词汇理解 / 朗读跟读 */
export type Practice = 'words' | 'reading' | 'listening' | 'vocab' | 'read';

export const PRACTICES: { value: Practice; label: string; hint: string }[] = [
  { value: 'words', label: '单词拼读', hint: '看、说、盖、写，学过的按练习方法复习' },
  { value: 'reading', label: '阅读理解', hint: '读短文做题' },
  { value: 'listening', label: '听力理解', hint: '先听后答' },
  { value: 'vocab', label: '词汇理解', hint: '全英文理解词义' },
  { value: 'read', label: '朗读跟读', hint: '读一遍，或跟着视频说' },
];

/** 做题的几种练习按这个顺序排：先理解，后巩固 */
const SET_MODES: PassageMode[] = ['reading', 'listening', 'vocab'];

export type MaterialKind = 'book' | 'passage' | 'clip';

/** 一个素材（词汇本 / 短文 / 场景片段）在新建页里的样子 */
export interface Material {
  /** b12 / p34 */
  key: string;
  kind: MaterialKind;
  /** 词汇本编号或短文编号 */
  id: number;
  title: string;
  /** 能用于单词拼读的词数（词汇本的词 / 短文的词汇） */
  wordCount: number;
  /** 题组（新到旧）；词汇本的挂在练习载体上 */
  sets: QuestionSetSummary[];
  /** 词汇本的练习载体（还没出过题为空） */
  carrierId: number | null;
  /** 短文的英语水平与英文词数 */
  level: string;
  textWords: number;
  /** 与所选词汇本相关的词数 */
  overlap: number;
  description: string;
  icon?: string;
  color?: string;
  tags: Tag[];
}

/** 候选 → 素材列表：词汇本在前，短文与场景片段按后端的相关度顺序 */
export function materialsFrom(c: PlanMaterialCandidates): Material[] {
  return [
    ...c.wordBooks.map(
      (b): Material => ({
        key: `b${b.id}`,
        kind: 'book',
        id: b.id,
        title: b.title,
        wordCount: b.wordCount,
        sets: b.sets,
        carrierId: b.carrierId,
        level: '',
        textWords: 0,
        overlap: 0,
        description: b.description,
        icon: b.icon,
        color: b.iconColor,
        tags: b.tags,
      })
    ),
    ...c.passages.map(
      (p): Material => ({
        key: `p${p.passage.id}`,
        kind: p.passage.origin === 'video' ? 'clip' : 'passage',
        id: p.passage.id,
        title: p.passage.title,
        wordCount: p.passage.targetWords.length,
        sets: p.sets,
        carrierId: null,
        level: p.passage.level,
        textWords: p.passage.wordCount,
        overlap: p.overlap,
        description: '',
        tags: p.passage.tags,
      })
    ),
  ];
}

/** 这个素材能不能做这种练习：ready 现在就能 / missing 要先出题 / na 不适用 */
export type Support = 'ready' | 'missing' | 'na';

export function support(m: Material, p: Practice): Support {
  const has = (mode: PassageMode) => m.sets.some((s) => s.mode === mode);
  switch (p) {
    case 'words':
      return m.wordCount > 0 ? 'ready' : 'na';
    case 'read':
      return m.kind === 'book' ? 'na' : 'ready';
    case 'vocab':
      return has('vocab') ? 'ready' : m.wordCount > 0 ? 'missing' : 'na';
    default:
      return m.kind === 'book' ? 'na' : has(p) ? 'ready' : 'missing';
  }
}

/** 素材和所选练习有关（至少能做其中一种）才列出来 */
export const relevant = (m: Material, practices: Practice[]) => practices.some((p) => support(m, p) !== 'na');

/** 做题 / 朗读的练习（排成计划里的短文任务） */
export const taskPractices = (practices: Practice[]) => practices.filter((p) => p !== 'words');

/** 默认排的题：每种所选的做题练习各挑最早的一套，按阅读 → 听力 → 词汇理解 */
export function defaultSetIds(m: Material, practices: Practice[]): number[] {
  return SET_MODES.filter((mode) => practices.includes(mode))
    .map((mode) => [...m.sets].reverse().find((s) => s.mode === mode)?.id)
    .filter((id): id is number => id !== undefined);
}

/** 要先出题的练习（所选的、这个素材适用但还没有题的） */
export const missingModes = (m: Material, practices: Practice[]): PassageMode[] =>
  SET_MODES.filter((mode) => practices.includes(mode) && support(m, mode) === 'missing');

/** 用户在「怎么练」里改过的：选的题与等待出题的方式 */
export interface DraftOverride {
  setIds: number[];
  pendingModes: PassageMode[];
}

/** 素材 → 安排里的一项（和做题 / 朗读都不沾边的素材没有这一项）。缺题的方式默认勾上「建好后自动出题」（D71） */
export function draftOf(m: Material, practices: Practice[], override?: DraftOverride): PlanPassageDraft | null {
  const tasks = taskPractices(practices);
  if (!tasks.some((p) => support(m, p) !== 'na')) return null;
  const generatable = missingModes(m, practices);
  return {
    passageId: m.kind === 'book' ? (m.carrierId ?? 0) : m.id,
    title: m.title,
    level: m.level,
    wordCount: m.kind === 'book' ? m.wordCount : m.textWords,
    sets: m.sets,
    setIds: override?.setIds ?? defaultSetIds(m, practices),
    doneSetIds: [],
    generatable,
    pendingModes: override?.pendingModes ?? generatable,
    isVideo: m.kind === 'clip',
    wordBookId: m.kind === 'book' ? m.id : undefined,
    readOnly: practices.includes('read'),
  };
}

/** 单词拼读的词从哪些素材来（按选择顺序；没词的不算） */
export function wordSourcesOf(selected: Material[], practices: Practice[]): PlanWordSources {
  if (!practices.includes('words')) return { bookIds: [], passageIds: [] };
  const withWords = selected.filter((m) => m.wordCount > 0);
  return {
    bookIds: withWords.filter((m) => m.kind === 'book').map((m) => m.id),
    passageIds: withWords.filter((m) => m.kind !== 'book').map((m) => m.id),
  };
}

/** 没填名称时按所选素材起名 */
export function autoPlanName(selected: Material[]): string {
  if (selected.length === 0) return '';
  const first = selected[0].title;
  return selected.length === 1 ? `${first} 学习计划` : `${first} 等 ${selected.length} 个素材的学习计划`;
}

// ==================== 已有计划的设置（D77）：和新建页同一套「练什么 → 素材 → 怎么练」 ====================

/** 计划里的一项练习（判断计划在练什么用） */
export interface PlanTaskLike {
  setId: number | null;
  mode: PassageMode;
  awaitingSet?: boolean;
}

/** 已有计划在练什么：有单词就有单词拼读；做题的按方式；没有题组也不等题的是朗读 */
export function practicesOfPlan(hasWords: boolean, tasks: PlanTaskLike[]): Practice[] {
  const set = new Set<Practice>(hasWords ? ['words'] : []);
  for (const t of tasks) set.add(t.setId === null && !t.awaitingSet ? 'read' : t.mode);
  return PRACTICES.map((p) => p.value).filter((p) => set.has(p));
}

/**
 * 换了练什么之后，计划里已有的一项怎么变：新加的做题方式按这个素材排上（有题用最早的一套，没题的等待出题）；
 * 去掉的方式把没做的题去掉（做过的保留）；能不能只朗读跟着「朗读跟读」走
 */
export function adjustDraft(d: PlanPassageDraft, m: Material, before: Practice[], after: Practice[]): PlanPassageDraft {
  const added = SET_MODES.filter((mode) => after.includes(mode) && !before.includes(mode));
  const removed = SET_MODES.filter((mode) => before.includes(mode) && !after.includes(mode));
  const modeOf = (id: number) => d.sets.find((s) => s.id === id)?.mode;
  let setIds = d.setIds.filter((id) => !removed.includes(modeOf(id) as PassageMode) || d.doneSetIds.includes(id));
  let pendingModes = (d.pendingModes ?? []).filter((mode) => !removed.includes(mode));
  for (const mode of added) {
    if (support(m, mode) === 'ready') {
      const first = [...m.sets].reverse().find((s) => s.mode === mode);
      if (first && !setIds.includes(first.id)) setIds = [...setIds, first.id];
    } else if (support(m, mode) === 'missing' && !pendingModes.includes(mode)) {
      pendingModes = [...pendingModes, mode];
    }
  }
  return { ...d, setIds, pendingModes, generatable: missingModes(m, after), readOnly: after.includes('read') };
}
