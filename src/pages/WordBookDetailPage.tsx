import React, { useRef, useCallback, useEffect, useState } from 'react';
import { DetailHeader } from '@/components/DetailHeader';
import { WordMaterialsSheet } from '@/components/WordMaterialsSheet/WordMaterialsSheet';
import { tagService } from '@/services/tagService';
import type { WordMaterialCount } from '@/types/material';
import type { WordQuery } from '@/types/wordbook';
import { ChevronDown, FileUp, Headphones, Loader2, History, MessagesSquare, MoreHorizontal, PanelLeft, Pencil, PencilLine, Plus, Sparkles, Table2, Trash2, SearchX } from 'lucide-react';
import { DialogueHistoryDialog } from './dialogue/DialogueHistoryDialog';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card } from '@/components/ui/card';
import { Skeleton } from '@/components/ui/skeleton';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { useToast } from '@/components/Toast/ToastContainer';
import { WordListTable, type WordDetail as WordListDetail } from '@/components/WordListTable';
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { WordBookFormDialog } from '@/components/WordBookFormDialog/WordBookFormDialog';
import { WordFormDialog } from '@/components/WordFormDialog/WordFormDialog';
import { BatchDeleteModal } from '@/components/BatchDeleteModal';
import { AddWordsDialog, type AddWordsSource } from '@/components/AddWordsDialog/AddWordsDialog';
import { PASSAGE_SORTS, PassageList } from '@/components/PassageList';
import { SortSelect, useSortPref } from '@/components/SortSelect';
import { EmptyState } from '@/components/EmptyState/EmptyState';
import { MetricCard } from '@/components/MetricCard/MetricCard';
import { WordBookIcon } from '@/components/WordBookIcon/WordBookIcon';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { WordCardsView } from './wordbook-detail/WordCardsView';
import { WordBookVocabPanel } from './wordbook-detail/WordBookVocabPanel';
import { usePageTitle } from '@/components/AppShell/pageTitle';
import { wordBookService } from '@/services';
import { useAudioPlayer } from '@/hooks/useAudioPlayer';
import { useJobs, useOnJobFinished } from '@/hooks/useJobs';
import { activeJobFor } from '@/components/Jobs';
import { BatchAnalysisPanel } from '@/components/AddWordsDialog/BatchAnalysisPanel';
import { formatDate } from '@/utils/datetime';
import {
  type Word,
  type WordBook,
  type WordTypeDistribution,
} from '@/types';
import type { NavigateFn } from '@/navigation';
import { PageError } from '@/components/PageError';
import { LinkedPlanList, useLinkedPlans } from '@/components/LinkedPlans';
import { InlineError } from '@/components/InlineError';
import { takePendingAddWords } from './wordbook-detail/pendingAddWords';
import { SEND_LABEL, SendIcon, sendToDevice } from '@/components/SendToDevice';


/** 后端单词 → 表格行 */
const toRow = (word: Word): WordListDetail => ({
  id: word.id,
  word: word.word,
  meaning: word.meaning,
  partOfSpeech: (word.part_of_speech || 'n.') as WordListDetail['partOfSpeech'],
  ipa: word.ipa || '',
  syllables: word.syllables || '',
  exampleSentence: word.examples?.[0]?.sentence,
  exampleTranslation: word.examples?.[0]?.translation,
  exampleCount: word.examples?.length ?? 0,
  phrase: word.kind === 'phrase',
});

const PAGE_SIZE = 20;

const WORD_SORTS = [
  { value: 'word', label: '字母顺序' },
  { value: 'newest', label: '最近添加' },
  { value: 'oldest', label: '最早添加' },
];

export interface WordBookDetailPageProps {
  /** 词汇本ID */
  id?: number;
  /** 打开时的页签 */
  tab?: 'words' | 'vocab' | 'passages' | 'plans';
  /** Navigation handler */
  onNavigate?: NavigateFn;
}

/**
 * 词汇本详情（shadcn，外壳由 AppShell 提供）：头部信息与操作、词性统计、单词表（分页 / 勾选批删 / 行操作）、关联计划。
 * 功能清单见 .claude/work/ui-shadcn-migration/feature-inventory.md §7。
 */
export const WordBookDetailPage: React.FC<WordBookDetailPageProps> = ({ id, tab: initialTab, onNavigate }) => {
  const audioPlayer = useAudioPlayer();
  const toast = useToast();

  const [wordBook, setWordBook] = useState<WordBook | null>(null);
  const { plans: linkedPlans, error: linkedPlansError, reload: reloadLinkedPlans } = useLinkedPlans('word_book', id);
  const [words, setWords] = useState<Word[]>([]);
  const [statistics, setStatistics] = useState<WordTypeDistribution | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [wordsLoading, setWordsLoading] = useState(false);
  const [currentPage, setCurrentPage] = useState(1);
  const [totalWords, setTotalWords] = useState(0);

  // 弹窗
  const [showEditModal, setShowEditModal] = useState(false);
  const [dialogueHistory, setDialogueHistory] = useState(false);
  const [showDeleteModal, setShowDeleteModal] = useState(false);
  /** 添加单词弹窗：null 为关闭，否则为打开时的来源 */
  // 刚新建的词汇本：直接打开「添加单词 · AI 生成」
  const [addWordsSource, setAddWordsSource] = useState<AddWordsSource | null>(() => (id !== undefined && takePendingAddWords(id) ? 'ai' : null));
  /** 单词表单：null 关闭；{ word: null } 手动添加；{ word } 编辑 */
  const [wordForm, setWordForm] = useState<{ word: Word | null } | null>(null);
  const [wordsToDelete, setWordsToDelete] = useState<WordListDetail[]>([]);
  const [batchDeleteError, setBatchDeleteError] = useState<string | null>(null);
  /** 页签（生成短文后切到「短文」） */
  const [tab, setTab] = useState<string>(initialTab ?? 'words');
  const [materials, setMaterials] = useState<Map<number, WordMaterialCount>>(new Map());
  const [materialsOf, setMaterialsOf] = useState<{ id: number; word: string } | null>(null);
  const [passageCount, setPassageCount] = useState<number | null>(null);
  const [vocabSetCount, setVocabSetCount] = useState<number | null>(null);
  const [passageSort, setPassageSort] = useSortPref('passages', PASSAGE_SORTS);
  const [deleteLoading, setDeleteLoading] = useState(false);
  const [deleteError, setDeleteError] = useState<string | null>(null);
  const [batchDeleteLoading, setBatchDeleteLoading] = useState(false);

  usePageTitle(wordBook?.title);

  /** 单词的显示方式：卡片（默认，逐个学）/ 表格（批量选择与操作）；记在本机 */
  const [wordView, setWordView] = useState<'cards' | 'table'>(() => {
    try {
      return localStorage.getItem('pindu.wordbook.view') === 'table' ? 'table' : 'cards';
    } catch {
      return 'cards';
    }
  });
  const changeWordView = (v: 'cards' | 'table') => {
    setWordView(v);
    try {
      localStorage.setItem('pindu.wordbook.view', v);
    } catch {
      // 只影响下次打开
    }
  };

  // 单词排序（后端排）：记在本机；用 ref 让 loadWords 不随排序重建
  const [wordSort, setWordSortPref] = useSortPref('words', WORD_SORTS);
  const wordSortRef = useRef(wordSort);
  /** 只看单词 / 只看词组（D45）；用 ref 让 loadWords 不随筛选重建 */
  const [wordKind, setWordKind] = useState<'all' | 'word' | 'phrase'>('all');
  const wordKindRef = useRef(wordKind);

  // 快速翻页时只采用最后一次请求的结果
  const wordsRequest = useRef(0);
  const loadWords = useCallback(
    async (page: number): Promise<void> => {
      if (!id) return;
      const seq = ++wordsRequest.current;
      setWordsLoading(true);
      const result = await wordBookService.getWordsByBookId(id, { sortBy: wordSortRef.current as WordQuery['sortBy'], kind: wordKindRef.current === 'all' ? undefined : wordKindRef.current }, { page, page_size: PAGE_SIZE });
      if (seq !== wordsRequest.current) return;
      if (result.success) {
        // 删掉最后一页的全部单词后，这一页已经不存在：退回到现在的最后一页
        const lastPage = Math.max(1, Math.ceil(result.data.total / PAGE_SIZE));
        if (result.data.data.length === 0 && page > lastPage) {
          setWordsLoading(false);
          return loadWords(lastPage);
        }
        setWords(result.data.data);
        setTotalWords(result.data.total);
        setCurrentPage(result.data.page);
      } else {
        toast.showError('无法加载单词列表', result.error);
      }
      setWordsLoading(false);
    },
    [id, toast]
  );

  const loadStatistics = useCallback(async () => {
    if (!id) return;
    const result = await wordBookService.getWordBookTypeStatistics(id);
    // 统计失败不影响主要功能
    if (result.success && result.data) setStatistics(result.data);
  }, [id]);

  /** 读取词汇本；失败返回原因 */
  const loadWordBook = useCallback(async (): Promise<string | null> => {
    if (!id) return '没有指定要打开的词汇本';
    const result = await wordBookService.getWordBookById(id);
    if (!result.success) return result.error;
    if (!result.data) return '它可能已被删除';
    setWordBook(result.data);
    return null;
  }, [id]);

  const loadAll = useCallback(async () => {
    if (!id) {
      setError('没有指定要打开的词汇本');
      setLoading(false);
      return;
    }
    setLoading(true);
    setError(null);
    const loadError = await loadWordBook();
    if (loadError) {
      setError(loadError);
      setLoading(false);
      return;
    }
    await Promise.all([loadWords(1), loadStatistics(), reloadLinkedPlans()]);
    setLoading(false);
  }, [id, loadWordBook, loadWords, loadStatistics, reloadLinkedPlans]);

  useEffect(() => {
    loadAll();
  }, [loadAll]);

  // 每个词出现在几个视频片段 / 短文里（次要信息，失败时不显示）
  useEffect(() => {
    if (!id) return;
    tagService.getBookWordMaterials(id).then((r) => r.success && setMaterials(new Map(r.data.map((c) => [c.wordId, c]))));
  }, [id, totalWords]);

  /** 单词变动后：刷新当前页、统计、词汇本计数 */
  const refreshAfterWordChange = async () => {
    await Promise.all([loadWords(currentPage), loadStatistics(), loadWordBook()]);
  };

  /** 这本词汇本正在进行的「分析并加入词汇本」任务：在单词页签里就地显示进度 */
  const jobs = useJobs();
  const analysisJob = wordBook ? activeJobFor(jobs, ['word_analysis'], 'id', wordBook.id) : undefined;

  // 「分析并加入词汇本」是后台任务：这本词汇本的任务结束时刷新（弹窗关了也一样）
  useOnJobFinished((job) => {
    if (job.kind === 'word_analysis' && (job.link?.params as { id?: number } | undefined)?.id === wordBook?.id) {
      void refreshAfterWordChange();
    }
  });

  const handleEditWord = (row: WordListDetail) => {
    // 当前页已有完整单词数据
    const word = words.find((w) => w.id === row.id);
    if (word) setWordForm({ word });
    else toast.showError('无法编辑这个单词', '单词列表可能已变化，请刷新后再试');
  };

  const handleConfirmBatchDelete = async () => {
    if (!wordBook || wordsToDelete.length === 0) return;
    setBatchDeleteLoading(true);
    setBatchDeleteError(null);
    // 后端单事务：要么全部删除，要么一个都不删
    const result = await wordBookService.deleteWords(
      wordBook.id,
      wordsToDelete.map((w) => w.id)
    );
    setBatchDeleteLoading(false);
    if (!result.success) {
      setBatchDeleteError(result.error);
      return;
    }
    toast.showSuccess(`已删除 ${result.data} 个单词`);
    setWordsToDelete([]);
    await refreshAfterWordChange();
  };


  /** 删除词汇本：软删除，提示里可以撤销（已删除的也能在词汇本列表的“已删除”里恢复） */
  const handleConfirmDelete = async () => {
    if (!wordBook) return;
    setDeleteLoading(true);
    setDeleteError(null);
    const result = await wordBookService.deleteWordBook(wordBook.id);
    setDeleteLoading(false);
    if (!result.success) {
      // 后端会说明原因（例如正在被哪些计划使用）
      setDeleteError(result.error);
      return;
    }
    setShowDeleteModal(false);
    const { id: bookId, title } = wordBook;
    toast.showToast({
      type: 'success',
      title: `已删除「${title}」`,
      action: {
        label: '撤销',
        onClick: async () => {
          const restored = await wordBookService.restoreWordBook(bookId);
          if (restored.success) {
            toast.showSuccess(`已恢复「${title}」`);
            onNavigate?.('wordbook-detail', { id: bookId });
          } else {
            toast.showError('无法恢复词汇本', restored.error);
          }
        },
      },
    });
    onNavigate?.('wordbooks');
  };

  const container = 'mx-auto flex w-full max-w-[1400px] flex-col gap-6 px-8 py-7';

  if (loading) {
    return (
      <div className={container}>
        <Skeleton className="h-14 w-96" />
        <div className="grid grid-cols-5 gap-3">
          {[0, 1, 2, 3, 4].map((i) => <Skeleton key={i} className="h-24 rounded-xl" />)}
        </div>
        <Skeleton className="h-96 rounded-xl" />
      </div>
    );
  }

  if (error || !wordBook) {
    return (
      <div className={container}>
        <PageError
          title="无法打开这个词汇本"
          message={error ?? '它可能已被删除'}
          onRetry={loadAll}
          back={{ label: '返回词汇本', onClick: () => onNavigate?.('wordbooks') }}
        />
      </div>
    );
  }

  const typeStats = statistics ?? { nouns: 0, verbs: 0, adjectives: 0, others: 0 };
  const metrics = [
    { label: '单词总数', value: wordBook.total_words || 0, unit: '个' },
    { label: '名词', value: typeStats.nouns, unit: '个' },
    { label: '动词', value: typeStats.verbs, unit: '个' },
    { label: '形容词', value: typeStats.adjectives, unit: '个' },
    { label: '其他', value: typeStats.others, unit: '个' },
  ];

  /** 词汇本的总条目数（不受单词 / 词组筛选影响）；筛选后的数量是 totalWords */
  const bookTotal = wordKind === 'all' ? totalWords : wordBook.total_words || 0;
  /** 当前筛选下条目的叫法 */
  const kindNoun = wordKind === 'phrase' ? '词组' : wordKind === 'word' ? '单词' : '条目';
  const kindControl = (bookTotal > 1 || wordKind !== 'all') && (
    <Select
      value={wordKind}
      onValueChange={(v) => {
        const next = v as typeof wordKind;
        setWordKind(next);
        wordKindRef.current = next;
        void loadWords(1);
      }}
    >
      <SelectTrigger className="w-24" aria-label="类型">
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        <SelectItem value="all">全部</SelectItem>
        <SelectItem value="word">单词</SelectItem>
        <SelectItem value="phrase">词组</SelectItem>
      </SelectContent>
    </Select>
  );
  const sortControl = bookTotal > 1 && (
    <SortSelect
      value={wordSort}
      options={WORD_SORTS}
      onChange={(v) => {
        setWordSortPref(v);
        wordSortRef.current = v;
        void loadWords(1);
      }}
    />
  );
  const viewToggle = (
    <ToggleGroup type="single" value={wordView} onValueChange={(v) => v && changeWordView(v as 'cards' | 'table')} className="rounded-lg bg-muted p-0.5" aria-label="显示方式">
      <ToggleGroupItem value="cards" className="h-7 rounded-md px-2.5 data-[state=on]:bg-background data-[state=on]:shadow-sm" aria-label="卡片" title="卡片">
        <PanelLeft />
      </ToggleGroupItem>
      <ToggleGroupItem value="table" className="h-7 rounded-md px-2.5 data-[state=on]:bg-background data-[state=on]:shadow-sm" aria-label="表格" title="表格">
        <Table2 />
      </ToggleGroupItem>
    </ToggleGroup>
  );
  const addWordsMenu = (
              <DropdownMenu>
                <DropdownMenuTrigger asChild>
                  <Button>
                    <Plus />
                    添加单词
                    <ChevronDown className="opacity-70" />
                  </Button>
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end" className="w-52">
                  <DropdownMenuItem onSelect={() => setAddWordsSource('ai')}>
                    <Sparkles />
                    AI 生成单词…
                  </DropdownMenuItem>
                  <DropdownMenuItem onSelect={() => setAddWordsSource('text')}>
                    <FileUp />
                    从文本提取…
                  </DropdownMenuItem>
                  <DropdownMenuSeparator />
                  <DropdownMenuItem onSelect={() => setWordForm({ word: null })}>
                    <PencilLine />
                    手动添加…
                  </DropdownMenuItem>
                </DropdownMenuContent>
              </DropdownMenu>
  );

  return (
    <div className={container}>
      {/* 头部：图标 + 名称 / 状态 / 标签 / 时间 + 操作 */}
      <DialogueHistoryDialog
        open={dialogueHistory}
        onOpenChange={setDialogueHistory}
        kind="word_book"
        refId={wordBook.id}
        onOpenRecord={(dialogueId) => onNavigate?.('dialogue-practice', { kind: 'word_book', refId: wordBook.id, dialogueId })}
      />
      <DetailHeader
        icon={<WordBookIcon icon={wordBook.icon} color={wordBook.icon_color} className="size-12 rounded-xl [&_svg]:size-6" />}
        title={wordBook.title}
        badges={wordBook.tags.map((tag) => (
          <Badge key={tag.id} variant="secondary">
            {tag.name}
          </Badge>
        ))}
        description={wordBook.description}
        meta={`创建于 ${formatDate(wordBook.created_at) || '未知'} · 更新于 ${formatDate(wordBook.updated_at) || '—'}`}
        actions={
        <>
          {/* 对话练习（D92）：用这本里还没记牢、常错的词跟 AI 老师对话 */}
          <Button variant="outline" onClick={() => onNavigate?.('dialogue-practice', { kind: 'word_book', refId: wordBook.id })} disabled={bookTotal === 0}>
            <MessagesSquare />
            对话练习
          </Button>
          <Button variant="outline" onClick={() => onNavigate?.('word-dictation', { bookId: wordBook.id })} disabled={bookTotal === 0}>
            <Headphones />
            听写
          </Button>
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button variant="outline" size="icon" aria-label="更多操作">
                <MoreHorizontal />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              {/* 编辑和发送、删除一样在 ⋯ 里（三个详情页一致） */}
              <DropdownMenuItem onSelect={() => setShowEditModal(true)}>
                <Pencil />
                编辑…
              </DropdownMenuItem>
              <DropdownMenuItem onSelect={() => setDialogueHistory(true)}>
                <History />
                对话练习记录…
              </DropdownMenuItem>
              <DropdownMenuItem onSelect={() => sendToDevice({ items: [{ kind: 'word_book', id: wordBook.id }], title: wordBook.title })}>
                <SendIcon />
                {SEND_LABEL}
              </DropdownMenuItem>
              <DropdownMenuSeparator />
              <DropdownMenuItem
                variant="destructive"
                onSelect={() => {
                  setDeleteError(null);
                  setShowDeleteModal(true);
                }}
              >
                <Trash2 />
                删除词汇本…
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        </>
        }
      />

      <section aria-label="词性统计" className="grid grid-cols-5 gap-3">
        {metrics.map((m) => (
          <MetricCard key={m.label} {...m} />
        ))}
      </section>

      <Tabs value={tab} onValueChange={setTab} className="gap-4">
        <TabsList>
          <TabsTrigger value="words" className="gap-1.5 px-3">
            单词<span className="text-xs text-muted-foreground tabular-nums">{bookTotal}</span>
          </TabsTrigger>
          <TabsTrigger value="plans" className="gap-1.5 px-3">
            关联计划{linkedPlans && <span className="text-xs text-muted-foreground tabular-nums">{linkedPlans.length}</span>}
          </TabsTrigger>
          <TabsTrigger value="vocab" className="gap-1.5 px-3">
            词汇理解{vocabSetCount != null && <span className="text-xs text-muted-foreground tabular-nums">{vocabSetCount}</span>}
          </TabsTrigger>
          <TabsTrigger value="passages" className="gap-1.5 px-3">
            短文{passageCount != null && <span className="text-xs text-muted-foreground tabular-nums">{passageCount}</span>}
          </TabsTrigger>
        </TabsList>

        <TabsContent value="words">
          {/* 正在分析要加入的单词：先显示进度（完成后单词出现在下面的列表里） */}
          {analysisJob && (
            <Card className="mb-4 gap-0 px-5 py-3">
              <BatchAnalysisPanel job={analysisJob} actions={{ stop: true }} />
            </Card>
          )}
          {bookTotal === 0 && !wordsLoading && wordKind === 'all' && analysisJob ? null : bookTotal === 0 && !wordsLoading && wordKind === 'all' ? (
            <EmptyState
              icon={<Sparkles />}
              title="这个词汇本还没有单词"
            >
              <div className="flex gap-2">
                <Button onClick={() => setAddWordsSource('ai')}>
                  <Sparkles />
                  AI 生成单词
                </Button>
                <Button variant="outline" onClick={() => setAddWordsSource('text')}>
                  <FileUp />
                  从文本提取
                </Button>
                <Button variant="ghost" onClick={() => setWordForm({ word: null })}>
                  <PencilLine />
                  手动添加
                </Button>
              </div>
            </EmptyState>
          ) : (
          wordView === 'cards' ? (
            <div className="flex flex-col gap-3">
              <div className="flex min-h-9 flex-wrap items-center gap-2">
                <div className="flex flex-1 items-baseline gap-2">
                  <h3 className="text-base font-semibold">单词列表</h3>
                  <span className="text-sm text-muted-foreground tabular-nums">共 {totalWords} 个{kindNoun}</span>
                </div>
                {kindControl}
                {sortControl}
                {viewToggle}
                {addWordsMenu}
              </div>
              {!wordsLoading && words.length === 0 ? (
                <EmptyState icon={<SearchX />} title={`没有${kindNoun}`} />
              ) : (
              <WordCardsView
                words={words}
                loading={wordsLoading}
                pagination={{ current: currentPage, pageSize: PAGE_SIZE, total: totalWords, onChange: loadWords }}
                materials={materials}
                onEdit={(w) => setWordForm({ word: w })}
                onDelete={(w) => setWordsToDelete([toRow(w)])}
                onPassage={(w) => onNavigate?.('create-passage', { bookIds: [wordBook.id], wordIds: [w.id] })}
                onOpenPassage={(passageId, isClip) => onNavigate?.('passage-detail', { passageId, clip: isClip || undefined })}
              />
              )}
            </div>
          ) : (
          <WordListTable
            words={words.map(toRow)}
            speak={audioPlayer.speak}
            onEditWord={handleEditWord}
            onDeleteWord={(w) => setWordsToDelete([w])}
            onBatchDelete={setWordsToDelete}
            materials={materials}
            onOpenMaterials={(w) => setMaterialsOf({ id: w.id, word: w.word })}
            onBatchPassage={(picked) => onNavigate?.('create-passage', { bookIds: [wordBook.id], wordIds: picked.map((w) => w.id) })}
            addAction={addWordsMenu}
            loading={wordsLoading}
            pagination={{ current: currentPage, pageSize: PAGE_SIZE, total: totalWords, onChange: loadWords }}
            toolbarExtra={<>{kindControl}{sortControl}{viewToggle}</>}
            emptyTitle={`没有${kindNoun}`}
          />
          )
          )}
        </TabsContent>

        <TabsContent value="plans">
          <LinkedPlanList
            plans={linkedPlans}
            error={linkedPlansError}
            onRetry={reloadLinkedPlans}
            emptyTitle="还没有学习计划用到这个词汇本"
            onOpen={(planId) => onNavigate?.('plan-detail', { planId })}
          />
        </TabsContent>

        {/* 词汇本也能出词汇理解题（D69）；forceMount：页签计数在首次打开前也能显示 */}
        <TabsContent value="vocab" forceMount className="data-[state=inactive]:hidden">
          <WordBookVocabPanel bookId={wordBook.id} wordCount={bookTotal} onNavigate={onNavigate} onCountChange={setVocabSetCount} />
        </TabsContent>

        {/* forceMount：页签计数在首次打开前也能显示 */}
        <TabsContent value="passages" forceMount className="data-[state=inactive]:hidden">
          <div className="flex flex-col gap-3">
            <div className="flex items-center justify-end gap-2">
              {(passageCount ?? 0) > 1 && <SortSelect value={passageSort} options={PASSAGE_SORTS} onChange={setPassageSort} className="mr-auto" />}
              {bookTotal > 0 && (
                <Button variant="outline" onClick={() => onNavigate?.('create-passage', { bookIds: [wordBook.id] })}>
                  <Plus />
                  用本词汇本生成短文
                </Button>
              )}
            </div>
            <PassageList
              bookId={wordBook.id}
              sortBy={passageSort}
              onOpen={(passageId) => onNavigate?.('passage-detail', { passageId })}
              onCountChange={setPassageCount}
            />
          </div>
        </TabsContent>
      </Tabs>


      <WordBookFormDialog isOpen={showEditModal} onClose={() => setShowEditModal(false)} wordBook={wordBook} onSaved={() => loadWordBook()} />
      <AlertDialog open={showDeleteModal} onOpenChange={(open) => !open && !deleteLoading && setShowDeleteModal(false)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>删除「{wordBook.title}」？</AlertDialogTitle>
            <AlertDialogDescription>
              词汇本和其中的 {wordBook.total_words || 0} 个单词会移到「已删除」，可以从那里恢复。
            </AlertDialogDescription>
          </AlertDialogHeader>
          {deleteError && <InlineError title="无法删除词汇本">{deleteError}</InlineError>}
          <AlertDialogFooter>
            <AlertDialogCancel disabled={deleteLoading}>取消</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={deleteLoading}
              onClick={(e) => {
                e.preventDefault(); // 失败时保持打开以显示原因
                handleConfirmDelete();
              }}
            >
              {deleteLoading && <Loader2 className="animate-spin" />}
              删除词汇本
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
      <WordFormDialog
        isOpen={wordForm !== null}
        onClose={() => setWordForm(null)}
        bookId={wordBook.id}
        word={wordForm?.word}
        onSaved={refreshAfterWordChange}
      />
      <AddWordsDialog
        isOpen={addWordsSource !== null}
        onClose={() => setAddWordsSource(null)}
        bookId={wordBook.id}
        bookTitle={wordBook.title}
        bookDescription={wordBook.description}
        onSceneSaved={(description) => setWordBook((prev) => (prev ? { ...prev, description } : prev))}
        initialSource={addWordsSource ?? 'ai'}
      />
      <BatchDeleteModal
        isOpen={wordsToDelete.length > 0}
        onClose={() => {
          setWordsToDelete([]);
          setBatchDeleteError(null);
        }}
        onConfirm={handleConfirmBatchDelete}
        words={wordsToDelete}
        deleting={batchDeleteLoading}
        error={batchDeleteError}
      />
      <WordMaterialsSheet word={materialsOf} onClose={() => setMaterialsOf(null)} onOpenPassage={(passageId, isClip) => onNavigate?.('passage-detail', { passageId, clip: isClip || undefined })} />
    </div>
  );
};
