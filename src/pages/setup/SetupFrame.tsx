import React, { createContext, useContext, useEffect, useRef } from 'react';
import { ArrowLeft, Check, Loader2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Label } from '@/components/ui/label';
import { cn } from '@/lib/utils';

/** 一屏做完后停多久再自动进入下一屏（主按钮先变成「已连接 ✓」，让人看到结果） */
const AUTO_NEXT_MS = 900;

/** 换屏时旧内容滑出用的时间；之后新内容滑入 */
export const LEAVE_MS = 160;

/** done 变成 true 后停一下自动调用 onNext（离开这一屏时取消） */
export function useAutoNext(done: boolean, onNext: () => void) {
  const latest = useRef(onNext);
  useEffect(() => {
    latest.current = onNext;
  });
  useEffect(() => {
    if (!done) return;
    const timer = setTimeout(() => latest.current(), AUTO_NEXT_MS);
    return () => clearTimeout(timer);
  }, [done]);
}

/** 所有屏共用的内容列：标题、表单、卡片、按钮都在这一列里，左右边缘对齐 */
const COLUMN = 'mx-auto w-full max-w-2xl px-8';

/** 换屏状态：往哪个方向走（1 下一屏，-1 上一屏）、旧内容是不是正在滑出 */
export interface SetupTransition {
  dir: 1 | -1;
  leaving: boolean;
}

const TransitionContext = createContext<SetupTransition>({ dir: 1, leaving: false });

/**
 * 设置向导的整窗外壳（换屏时不重建）：顶部进度圆点 + 窗口正中的一块内容。
 * 每一屏（标题、表单、按钮）是一个整体，在窗口里上下居中；内容比窗口高时可以滚动。
 */
export const SetupShell: React.FC<{ index: number; total: number; transition: SetupTransition; children: React.ReactNode }> = ({
  index,
  total,
  transition,
  children,
}) => {
  const main = useRef<HTMLElement>(null);
  // 新的一屏从顶部开始
  useEffect(() => {
    main.current?.scrollTo({ top: 0 });
  }, [index]);
  return (
    <TransitionContext.Provider value={transition}>
      <div className="flex h-svh flex-col overflow-hidden bg-background select-none">
        <div className="flex h-14 shrink-0 items-center justify-center gap-2" aria-label={total > 1 ? `第 ${index + 1} 屏，共 ${total} 屏` : undefined}>
          {/* 只设一屏（从清单、功能入口进来）时不显示进度 */}
          {total > 1 && Array.from({ length: total }, (_, i) => (
            <span
              key={i}
              className={cn(
                'h-2 rounded-full transition-all duration-300 ease-out motion-reduce:transition-none',
                i === index ? 'w-6 bg-primary' : i < index ? 'w-2 bg-primary/40' : 'w-2 bg-muted',
              )}
            />
          ))}
        </div>
        <main ref={main} className="min-h-0 flex-1 overflow-x-hidden overflow-y-auto">
          {/* 底部多留一些，抵掉顶部圆点那一条，让内容在整个窗口里看起来居中 */}
          <div className="flex min-h-full flex-col justify-center pt-6 pb-20">
            <div className={COLUMN}>{children}</div>
          </div>
        </main>
      </div>
    </TransitionContext.Provider>
  );
};

export interface SetupPrimary {
  label: string;
  onClick?: () => void;
  /** 正在做（转圈，整屏的按钮都不能点） */
  busy?: boolean;
  /** 做完了（打勾，等着自动进入下一屏，按钮都不能点） */
  done?: boolean;
  /** 还不能做（比如还没粘贴密钥） */
  disabled?: boolean;
  /** 这是「跳过」：只设一屏时不显示（左边「返回」已经是离开） */
  skip?: boolean;
}

export interface SetupFrameProps {
  /** 标题上方的图标（每屏一个） */
  icon: React.ReactNode;
  /** 图标不套底色方块（欢迎页的应用图标） */
  bareIcon?: boolean;
  title: string;
  /** 标题下的一句话 */
  description?: string;
  /** 右边：下一步（每屏只有这一个主操作，这一屏的事就在这里做） */
  primary: SetupPrimary;
  /** 左边：上一步；第一屏没有 */
  onBack?: () => void;
  /** 左边按钮的字（只设一屏时是「返回」） */
  backLabel?: string;
  /** 只设一屏：右边是「跳过」时不显示 */
  hideSkip?: boolean;
  /** 左边：稍后设置（结束向导）；只在第一屏 */
  onLater?: () => void;
  children?: React.ReactNode;
}

/**
 * 一屏：图标 + 标题 + 说明 + 表单 + 按钮，作为一个整体在窗口正中，随换屏方向滑入滑出（系统设了减少动态效果时不动）。
 * 按钮紧跟在内容下面、与内容同宽：左边「上一步」（第一屏是「稍后设置」），右边下一步。做事、做完、换屏时按钮都锁住。
 */
export const SetupFrame: React.FC<SetupFrameProps> = ({ icon, bareIcon, title, description, primary, onBack, backLabel = '上一步', hideSkip, onLater, children }) => {
  const { dir, leaving } = useContext(TransitionContext);
  const locked = Boolean(primary.busy || primary.done || leaving);
  const motion = leaving
    ? cn('animate-out fade-out fill-mode-forwards duration-150 ease-in', dir > 0 ? 'slide-out-to-left-8' : 'slide-out-to-right-8')
    : cn('animate-in fade-in duration-300 ease-out', dir > 0 ? 'slide-in-from-right-8' : 'slide-in-from-left-8');

  return (
    <div className={cn('flex flex-col gap-8 motion-reduce:animate-none', motion)}>
      <header className="flex flex-col items-center gap-3 text-center">
        {bareIcon ? (
          icon
        ) : (
          <div className="flex size-14 items-center justify-center rounded-2xl bg-primary/10 text-primary [&_svg]:size-7">{icon}</div>
        )}
        <h1 className="text-2xl font-semibold tracking-tight">{title}</h1>
        {description && <p className="text-sm text-muted-foreground">{description}</p>}
      </header>
      {children}
      <div className="flex items-center justify-between gap-2 pt-2">
        {onBack ? (
          <Button variant="outline" onClick={onBack} disabled={locked} className="min-w-28">
            <ArrowLeft />
            {backLabel}
          </Button>
        ) : onLater ? (
          <Button variant="outline" onClick={onLater} disabled={locked} className="min-w-28">
            稍后设置
          </Button>
        ) : (
          <span />
        )}
        {hideSkip && primary.skip ? (
          <span />
        ) : (
        <Button
          onClick={() => !locked && primary.onClick?.()}
          disabled={primary.disabled && !locked}
          aria-disabled={locked || primary.disabled}
          className={cn('min-w-28', locked && 'pointer-events-none')}
        >
          {primary.busy ? <Loader2 className="animate-spin" /> : primary.done ? <Check className="animate-in zoom-in-50 duration-200" /> : null}
          {primary.label}
        </Button>
        )}
      </div>
    </div>
  );
};

/** 一个表单字段：标签在上、左对齐，与内容列同宽 */
export const SetupField: React.FC<{ label: string; htmlFor?: string; children: React.ReactNode }> = ({ label, htmlFor, children }) => (
  <div className="flex flex-col gap-2">
    <Label htmlFor={htmlFor}>{label}</Label>
    {children}
  </div>
);

/** 选项卡片里的图标 + 名字（+ 一行小字） */
export const ChoiceContent: React.FC<{ icon?: React.ElementType; label: string; hint?: string }> = ({ icon: Icon, label, hint }) => (
  <span className="flex flex-col items-center gap-1.5 text-center">
    {Icon && <Icon className="mb-1 size-6" />}
    <span className="text-sm font-medium">{label}</span>
    {hint && <span className="text-xs font-normal text-muted-foreground">{hint}</span>}
  </span>
);

/** 选项卡片网格（ToggleGroup 上用）：等宽列铺满内容列 */
export const choiceGridClass = 'grid w-full gap-3';

/** 选项卡片（ToggleGroupItem 上用）：铺满网格的一格、高度一致、可以换行 */
export const choiceCardClass =
  'h-28 w-full min-w-0 shrink rounded-xl border bg-card px-4 whitespace-normal shadow-none hover:bg-accent hover:text-foreground data-[state=on]:border-primary data-[state=on]:bg-primary/5 data-[state=on]:text-foreground';
