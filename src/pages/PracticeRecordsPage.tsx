import React, { useState } from 'react';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { PageHeader } from '@/components/PageHeader/PageHeader';
import { PracticeRecordList, PracticeStatsCard } from '@/components/PracticeHistory';
import { MODE_TAB_TITLE, PRACTICE_KIND_LABEL } from '@/utils/passage';
import type { NavigateFn } from '@/navigation';
import type { PassageMode, PracticeMaterialKind, PracticeRecordQuery } from '@/types/passage';

export interface PracticeRecordsPageProps {
  onNavigate?: NavigateFn;
}

const ALL = 'all';

/** 一个筛选下拉（「全部」= 不筛） */
function FilterSelect<T extends string>({ label, value, options, onChange }: { label: string; value: T | undefined; options: [T, string][]; onChange: (v: T | undefined) => void }) {
  return (
    <Select value={value ?? ALL} onValueChange={(v) => onChange(v === ALL ? undefined : (v as T))}>
      <SelectTrigger className="w-36" aria-label={label}>
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        <SelectItem value={ALL}>全部{label}</SelectItem>
        {options.map(([v, text]) => (
          <SelectItem key={v} value={v}>
            {text}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

/**
 * 练习记录（D86）：短文、场景片段、词汇本的题组每一次作答，计划里做的与自由练习都在；
 * 没做完的在前可以接着做，完成的可以回看当时的每道题。上面是全部练习的统计。
 */
export const PracticeRecordsPage: React.FC<PracticeRecordsPageProps> = ({ onNavigate }) => {
  const [kind, setKind] = useState<PracticeMaterialKind | undefined>();
  const [mode, setMode] = useState<PassageMode | undefined>();
  const [source, setSource] = useState<PracticeRecordQuery['source']>();
  const query: PracticeRecordQuery = { kind, mode, source };
  const filtered = Boolean(kind || mode || source);

  return (
    <div className="mx-auto flex w-full max-w-[1100px] flex-col gap-6 px-8 py-7">
      <PageHeader title="练习记录" description="短文、场景片段和词汇本里做过的每一套题" />
      <PracticeStatsCard query={{}} />
      <div className="flex flex-wrap items-center gap-2">
        <FilterSelect label="素材" value={kind} options={Object.entries(PRACTICE_KIND_LABEL) as [PracticeMaterialKind, string][]} onChange={setKind} />
        <FilterSelect label="练习方式" value={mode} options={(['reading', 'listening', 'vocab'] as const).map((m) => [m, MODE_TAB_TITLE[m]])} onChange={setMode} />
        <FilterSelect<'plan' | 'free'> label="来源" value={source} options={[['plan', '计划里做的'], ['free', '自由练习']]} onChange={setSource} />
      </div>
      <PracticeRecordList query={query} showMaterial fromRecords onNavigate={onNavigate} emptyTitle={filtered ? '没有符合条件的练习' : '还没有练习记录'}
        emptyDescription={filtered ? '换个筛选条件看看' : undefined}
      />
    </div>
  );
};
