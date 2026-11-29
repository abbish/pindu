import React from 'react';
import type { PaperGroup } from '@/types/exam';
import { FillGroupView, ItemNumber, MatchGroupView, OrderGroupView, SelectGroupView, WriteGroupView, itemDomId, type GroupAnswerProps } from './ItemViews';
import { SpeakItem } from './SpeakItem';
import { ExamFigures } from './ExamFigure';
import { ExamMarkdown } from './ExamMarkdown';
import { groupHeading, noteText } from '@/utils/examDisplay';
import { isAnswered } from './paper';

/** 题组的标题：题型名称 + 作答说明 + 每题几分 */
export const GroupHeader: React.FC<{ group: PaperGroup; numbers: Map<number, string>; sectionTitle?: string }> = ({ group, numbers, sectionTitle = '' }) => {
  const first = numbers.get(group.items[0]?.id ?? -1);
  const last = numbers.get(group.items[group.items.length - 1]?.id ?? -1);
  return (
    <header className="flex flex-col gap-1">
      <h3 className="flex items-baseline gap-2 font-semibold select-none">
        {groupHeading(sectionTitle, group.typeName)}
        {first != null && (
          <span className="text-sm font-normal text-muted-foreground tabular-nums">
            {first === last ? `第 ${first} 题` : `第 ${first}–${last} 题`} · 每题 {group.points} 分
          </span>
        )}
      </h3>
      {noteText(group.instructions) && <ExamMarkdown text={noteText(group.instructions)} className="text-sm text-muted-foreground" />}
      <ExamFigures figures={group.figures} />
    </header>
  );
};

export interface GroupViewProps extends GroupAnswerProps {
  attemptId: number;
  /** 所在部分的标题：题组名称和它一样时不再显示 */
  sectionTitle?: string;
  /** 正在准备 / 录音的那道口头作答（同时只录一题：别的口头作答先不能开始）；没有为 null */
  speakBusyId: number | null;
  onSpeakBusyChange: (itemId: number, busy: boolean) => void;
}

/** 一组题的作答：按原型分派 */
const GroupViewInner: React.FC<GroupViewProps> = ({ attemptId, sectionTitle, speakBusyId, onSpeakBusyChange, ...props }) => {
  const { group, numbers, responses, onChange, disabled } = props;
  const params = group.params;
  let body: React.ReactNode = null;
  switch (params.prototype) {
    case 'select':
      body = <SelectGroupView {...props} />;
      break;
    case 'match':
      body = <MatchGroupView {...props} />;
      break;
    case 'fill':
      body = <FillGroupView {...props} />;
      break;
    case 'order':
      body = <OrderGroupView {...props} />;
      break;
    case 'write':
      body = <WriteGroupView {...props} />;
      break;
    case 'speak':
      body = (
        <div className="flex flex-col gap-6">
          {group.items.map((item) => (
            <div key={item.id} id={itemDomId(item.id)} className="flex scroll-mt-24 items-start gap-3">
              <ItemNumber n={numbers.get(item.id)} answered={isAnswered(responses[item.id])} className="mt-0.5" />
              <div className="min-w-0 flex-1">
                <SpeakItem
                  attemptId={attemptId}
                  item={item}
                  mode={params.mode}
                  prepSec={params.prepSec}
                  speakSec={params.speakSec}
                  response={responses[item.id]}
                  // 录音已经由后端记进作答，只更新本地状态
                  onSaved={(r) => onChange(item.id, r)}
                  // 只因别的题在录音而不能开始；自己正在录时 disabled 只看是否停止作答（停止作答会截停准备和录音）
                  disabled={disabled || (speakBusyId != null && speakBusyId !== item.id)}
                  onBusyChange={(busy) => onSpeakBusyChange(item.id, busy)}
                />
              </div>
            </div>
          ))}
        </div>
      );
      break;
  }
  return (
    <section className="flex flex-col gap-4 rounded-xl border bg-card p-5">
      <GroupHeader group={group} numbers={numbers} sectionTitle={sectionTitle} />
      {body}
    </section>
  );
};

/** 只比这一组题的作答：一题作答变了，别的组不重渲染（大卷子打字不卡） */
function sameGroupProps(a: GroupViewProps, b: GroupViewProps): boolean {
  if (
    a.group !== b.group ||
    a.attemptId !== b.attemptId ||
    a.sectionTitle !== b.sectionTitle ||
    a.numbers !== b.numbers ||
    a.onChange !== b.onChange ||
    a.disabled !== b.disabled ||
    a.speakBusyId !== b.speakBusyId ||
    a.onSpeakBusyChange !== b.onSpeakBusyChange
  )
    return false;
  return a.responses === b.responses || a.group.items.every((it) => a.responses[it.id] === b.responses[it.id]);
}

export const GroupView = React.memo(GroupViewInner, sameGroupProps);
