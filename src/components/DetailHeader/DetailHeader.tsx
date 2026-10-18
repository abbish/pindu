import React from 'react';

export interface DetailHeaderProps {
  /** 标题左边的图标（如词汇本图标），没有就不留位置 */
  icon?: React.ReactNode;
  title: React.ReactNode;
  /** 标题后面的徽章：状态、水平、标签 */
  badges?: React.ReactNode;
  /** 说明（用户写的描述、场景），可选中复制 */
  description?: React.ReactNode;
  /** 小字一行：数量、日期、来源 */
  meta?: React.ReactNode;
  /** 标题区下面的补充（如标签列表） */
  extra?: React.ReactNode;
  /** 右边的操作：最多一个主按钮 + 一个次要按钮 + ⋯（编辑、发送、删除都在 ⋯ 里） */
  actions?: React.ReactNode;
}

/**
 * 详情页的页头（D83，计划、词汇本、短文三个详情页共用）：左边图标、标题与徽章、说明、小字信息，右边操作。
 * 列表页用 PageHeader；详情页用它，三处的字号、间距、操作位置一致。
 */
export const DetailHeader: React.FC<DetailHeaderProps> = ({ icon, title, badges, description, meta, extra, actions }) => (
  <div className="flex items-start justify-between gap-4">
    <div className="flex min-w-0 items-start gap-3">
      {icon}
      <div className="min-w-0 space-y-1">
        <div className="flex flex-wrap items-center gap-2">
          <h1 className="truncate text-2xl font-semibold tracking-tight select-text">{title}</h1>
          {badges}
        </div>
        {description && <p className="text-sm text-muted-foreground select-text">{description}</p>}
        {meta && <p className="text-xs text-muted-foreground">{meta}</p>}
        {extra}
      </div>
    </div>
    {actions && <div className="flex shrink-0 items-center gap-2">{actions}</div>}
  </div>
);
