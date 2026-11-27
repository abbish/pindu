import { useEffect, useState } from 'react';
import { passageService } from '@/services/passageService';
import { wordBookService } from '@/services/wordbookService';
import type { ExamDetail } from '@/types/exam';

/** 题组与出卷方向里用到的素材的名字（试卷详情只带编号） */
export interface MaterialTitles {
  /** 短文 / 场景片段：标题与是否片段 */
  passages: Record<number, { title: string; isClip: boolean } | null>;
  /** 词汇本标题 */
  books: Record<number, string | null>;
}

/** 收集试卷里用到的短文与词汇本编号 */
function idsOf(exam: ExamDetail | null): { passages: number[]; books: number[] } {
  const passages = new Set<number>();
  const books = new Set<number>();
  for (const section of exam?.sections ?? []) {
    for (const group of section.groups) {
      if (group.material.source === 'passage') passages.add(group.material.passageId);
      if (group.material.source === 'word_book') books.add(group.material.bookId);
    }
  }
  for (const m of exam?.direction.materials ?? []) (m.kind === 'passage' ? passages : books).add(m.id);
  return { passages: [...passages], books: [...books] };
}

/**
 * 按编号读素材的名字（读过的不再读）；读不到的记为 null（已删除），显示时说「素材已删除」。
 * 次要信息：读失败不报错。
 */
export function useMaterialTitles(exam: ExamDetail | null): MaterialTitles {
  const [titles, setTitles] = useState<MaterialTitles>({ passages: {}, books: {} });
  const { passages, books } = idsOf(exam);
  const key = `${passages.join(',')}|${books.join(',')}`;

  useEffect(() => {
    let stale = false;
    const missingPassages = passages.filter((id) => !(id in titles.passages));
    const missingBooks = books.filter((id) => !(id in titles.books));
    if (missingPassages.length === 0 && missingBooks.length === 0) return;
    Promise.all([
      Promise.all(missingPassages.map((id) => passageService.getPassage(id))),
      Promise.all(missingBooks.map((id) => wordBookService.getWordBookById(id))),
    ]).then(([ps, bs]) => {
      if (stale) return;
      setTitles((prev) => ({
        passages: {
          ...prev.passages,
          ...Object.fromEntries(missingPassages.map((id, i) => [id, ps[i].success ? { title: ps[i].data.title, isClip: ps[i].data.origin === 'video' } : null])),
        },
        books: { ...prev.books, ...Object.fromEntries(missingBooks.map((id, i) => [id, bs[i].success ? bs[i].data.title : null])) },
      }));
    });
    return () => {
      stale = true;
    };
    // 只在用到的编号变化时重新读
  }, [key]);

  return titles;
}
