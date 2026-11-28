import React, { useEffect, useState } from 'react';
import { BookPlus, Check, Loader2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { useToast } from '@/components';
import { InlineError } from '@/components/InlineError';
import { wordBookService } from '@/services/wordbookService';
import { wordAnalysisService } from '@/services/wordAnalysisService';
import type { WordBook } from '@/types';
import type { DialogueNewWord } from '@/types/dialogue';

/**
 * 值得记下的词：学生勾选后加进一个词汇本（练词汇本时默认就是这本），走「添加单词」同一条路径——后台做拼读分析，好了进词汇本。
 * AI 老师不直接改词汇本，由学生自己决定（D92）。
 */
export const NewWordsAdd: React.FC<{ words: DialogueNewWord[]; defaultBookId?: number }> = ({ words, defaultBookId }) => {
  const toast = useToast();
  const [books, setBooks] = useState<WordBook[] | null>(null);
  const [bookId, setBookId] = useState<string>(defaultBookId ? String(defaultBookId) : '');
  const [picked, setPicked] = useState<string[]>(words.map((w) => w.word));
  const [adding, setAdding] = useState(false);
  const [added, setAdded] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    void wordBookService.getAllWordBooks(false, 'normal').then((r) => {
      if (!r.success) return setError(r.error);
      setBooks(r.data);
      if (!bookId && r.data.length > 0) setBookId(String(r.data[0].id));
    });
  }, []);

  const left = words.filter((w) => !added.includes(w.word));
  if (left.length === 0 && added.length > 0) {
    return (
      <div className="flex items-center gap-1.5 text-xs text-muted-foreground">
        <Check className="size-3.5 text-success" />
        已在后台加进词汇本，分析好就能在词汇本里看到
      </div>
    );
  }

  const add = async () => {
    const id = Number(bookId);
    const chosen = left.filter((w) => picked.includes(w.word));
    if (!id || chosen.length === 0) return;
    setAdding(true);
    setError(null);
    const existing = await wordBookService.findExistingWords(id, chosen.map((w) => w.word));
    const have = new Set(existing.success ? existing.data.map((w) => w.toLowerCase()) : []);
    const fresh = chosen.filter((w) => !have.has(w.word.toLowerCase()));
    if (fresh.length > 0) {
      const result = await wordAnalysisService.startWordAnalysis({ bookId: id, words: fresh.map((w) => w.word), meanings: fresh.map((w) => w.meaning) });
      if (!result.success) {
        setAdding(false);
        return setError(result.error);
      }
    }
    setAdding(false);
    setAdded((list) => [...list, ...chosen.map((w) => w.word)]);
    const book = books?.find((b) => b.id === id)?.title ?? '词汇本';
    toast.showSuccess(
      fresh.length > 0 ? `已开始把 ${fresh.length} 个词加进《${book}》` : `这些词《${book}》里已经有了`,
      fresh.length > 0 ? '拼读分析好就能在词汇本里看到' : undefined
    );
  };

  return (
    <div className="flex flex-col gap-2">
      <ul className="flex flex-col gap-1.5">
        {left.map((w) => (
          <li key={w.word} className="flex items-start gap-2 rounded-lg border bg-background px-3 py-2 text-sm">
            <Checkbox
              className="mt-0.5"
              checked={picked.includes(w.word)}
              onCheckedChange={(on) => setPicked((list) => (on ? [...list, w.word] : list.filter((x) => x !== w.word)))}
              aria-label={`选上 ${w.word}`}
            />
            <div className="min-w-0 flex-1">
              <span className="font-medium">{w.word}</span>
              <span className="ml-2 text-muted-foreground">{w.meaning}</span>
              {w.example && <div className="mt-0.5 select-text text-xs text-muted-foreground">{w.example}</div>}
            </div>
          </li>
        ))}
      </ul>
      {books && books.length > 0 && (
        <div className="flex items-center gap-2">
          <Select value={bookId} onValueChange={setBookId}>
            <SelectTrigger size="sm" className="min-w-0 flex-1">
              <SelectValue placeholder="选一个词汇本" />
            </SelectTrigger>
            <SelectContent>
              {books.map((b) => (
                <SelectItem key={b.id} value={String(b.id)}>
                  {b.title}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          <Button size="sm" variant="outline" disabled={adding || picked.filter((p) => left.some((w) => w.word === p)).length === 0} onClick={() => void add()}>
            {adding ? <Loader2 className="animate-spin" /> : <BookPlus />}
            加进词汇本
          </Button>
        </div>
      )}
      {error && <InlineError title="没能加进词汇本">{error}</InlineError>}
    </div>
  );
};
