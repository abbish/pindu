import React, { useEffect } from 'react';
import { Skeleton } from '@/components/ui/skeleton';
import { PageHeader } from '@/components/PageHeader/PageHeader';
import { PageError } from '@/components/PageError';
import { BadgeLadder } from '@/components/Badges';
import { useAsyncData } from '@/hooks/useAsyncData';
import { studyService } from '@/services/studyService';

/** 我的徽章（D88）：七枚徽章各自的五级阶梯、门槛与得到的日期；打开就算看过了 */
export const BadgesPage: React.FC = () => {
  const { data, loading, error, refresh } = useAsyncData(async () => {
    const result = await studyService.getBadges();
    if (!result.success) throw new Error(result.error);
    return result.data;
  });

  // 打开徽章页：升了级的都算看过了（下次不再标「新」）
  useEffect(() => {
    const news = data?.badges.filter((b) => b.isNew).map((b) => b.id) ?? [];
    if (news.length > 0) void studyService.markBadgesSeen(news);
  }, [data]);

  return (
    <div className="mx-auto flex w-full max-w-[1100px] flex-col gap-4 px-8 py-7">
      <PageHeader
        title="我的徽章"
        description={`七枚徽章，每枚从青铜升到钻石。${data ? `已经点亮 ${data.earned} / ${data.total} 颗星。` : ''}坚持学、多读多练，每一级都要真的进步才能升上去，升过的不会降。`}
      />
      {error ? (
        <PageError title="徽章没能加载" message={error.message} onRetry={refresh} />
      ) : loading && !data ? (
        <Skeleton className="h-96 rounded-xl" />
      ) : (
        data?.badges.map((b) => <BadgeLadder key={b.id} badge={b} />)
      )}
    </div>
  );
};
