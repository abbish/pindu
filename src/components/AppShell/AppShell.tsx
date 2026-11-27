import React, { useCallback, useEffect, useRef, useState } from 'react';
import { BookOpen, CalendarDays, ChevronDown, ChevronLeft, ChevronRight, ChevronUp, Clapperboard, ClipboardCheck, FileText, GraduationCap, Hash, Home, ListChecks, Moon, Settings, Sun } from 'lucide-react';
import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupContent,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarInset,
  SidebarMenu,
  SidebarMenuBadge,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarProvider,
  SidebarTrigger,
} from '@/components/ui/sidebar';
import { Separator } from '@/components/ui/separator';
import {
  Breadcrumb,
  BreadcrumbItem,
  BreadcrumbLink,
  BreadcrumbList,
  BreadcrumbPage,
  BreadcrumbSeparator,
} from '@/components/ui/breadcrumb';
import { PageTitleContext } from './pageTitle';
import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from '@/components/ui/tooltip';
import { Button } from '@/components/ui/button';
import { useTheme } from '@/hooks/useTheme';
import { PAGE_TITLE, TOP_LEVEL_OF, type NavigateFn, type PageKey, type TopLevelPage } from '@/navigation';
import { JobsNavItem, ModuleJobBadge } from '@/components/Jobs';
import { TutorActivityBadge } from '@/components/TutorActivity';
import { QuickAsk } from '@/components/QuickAsk';
import { UpdateBanner } from '../UpdateBanner';
import { useOnJobFinished } from '@/hooks/useJobs';
import { markNavSeen } from '@/hooks/useNavSeen';
import { refreshTagUsage, tagTotal, useTagUsage } from '@/hooks/useTagUsage';
import type { JobModule } from '@/types/job';

export interface AppShellProps {
  /** 当前页面键（决定侧边栏高亮与顶栏标题） */
  page: PageKey;
  /** 页面跳转 */
  onNavigate: NavigateFn;
  /**
   * 从别处进入时的上级路径（替代默认的「一级页面 ›」），如从计划打开短文：
   * 侧边栏高亮 section，面包屑为 section › trail… › 当前标题
   */
  parent?: { section: TopLevelPage; trail: { label: string; onClick: () => void }[] };
  /** 正在看的标签（侧边栏「标签」分组高亮） */
  activeTagId?: number;
  /** 浏览历史：标题栏的后退 / 前进 */
  history?: { canBack: boolean; canForward: boolean; onBack: () => void; onForward: () => void };
  /** 页面内容（外壳只负责框架，内容区是唯一滚动区域） */
  children: React.ReactNode;
}

/** jobs：这个模块的后台任务显示在菜单右侧 */
type NavItem = { key: TopLevelPage; label: string; icon: React.ComponentType; jobs?: JobModule };

/** 侧边栏分组：一级功能（无标题）+ 素材库（词汇本、短文） */
const NAV_GROUPS: { label?: string; items: NavItem[] }[] = [
  {
    items: [
      { key: 'home', label: '首页', icon: Home },
      { key: 'plans', label: '计划', icon: ListChecks, jobs: 'plans' },
      { key: 'calendar', label: '日历', icon: CalendarDays },
      { key: 'tutor', label: 'AI 老师', icon: GraduationCap },
    ],
  },
  {
    label: '素材库',
    items: [
      { key: 'wordbooks', label: '词汇本', icon: BookOpen, jobs: 'wordbooks' },
      { key: 'passages', label: '短文库', icon: FileText, jobs: 'passages' },
      { key: 'videos', label: '视频库', icon: Clapperboard, jobs: 'videos' },
      { key: 'exams', label: '试卷库', icon: ClipboardCheck, jobs: 'exams' },
    ],
  },
];

const SIDEBAR_OPEN_KEY = 'sidebar-open';

/** 「标签」分组默认显示几个（其余点「更多」展开） */
const TAG_NAV_LIMIT = 8;

/**
 * 侧边栏「标签」分组：有素材的标签按素材数从多到少，点开是这个标签下的全部素材（标签页）。
 * 换页、后台任务结束时重新读数量（素材增删、AI 打了新标签）；侧栏收起成图标时不显示。
 */
const TagNav: React.FC<{ page: PageKey; activeTagId?: number; onNavigate: NavigateFn }> = ({ page, activeTagId, onNavigate }) => {
  const tags = useTagUsage();
  const [expanded, setExpanded] = useState(false);
  useEffect(() => {
    void refreshTagUsage();
  }, [page]);
  useOnJobFinished(() => void refreshTagUsage());

  const used = (tags ?? []).filter((t) => tagTotal(t) > 0).sort((a, b) => tagTotal(b) - tagTotal(a) || a.name.localeCompare(b.name, 'zh-Hans-CN'));
  if (used.length === 0) return null;
  const activeIndex = used.findIndex((t) => t.id === activeTagId);
  const shown = expanded || activeIndex >= TAG_NAV_LIMIT ? used : used.slice(0, TAG_NAV_LIMIT);
  return (
    <SidebarGroup className="group-data-[collapsible=icon]:hidden">
      <SidebarGroupLabel>标签</SidebarGroupLabel>
      <SidebarGroupContent>
        <SidebarMenu>
          {shown.map((t) => (
            <SidebarMenuItem key={t.id}>
              <SidebarMenuButton isActive={page === 'tag' && t.id === activeTagId} onClick={() => onNavigate('tag', { tagId: t.id })}>
                <Hash />
                <span>{t.name}</span>
              </SidebarMenuButton>
              <SidebarMenuBadge className="text-muted-foreground">{tagTotal(t)}</SidebarMenuBadge>
            </SidebarMenuItem>
          ))}
          {used.length > TAG_NAV_LIMIT && activeIndex < TAG_NAV_LIMIT && (
            <SidebarMenuItem>
              <SidebarMenuButton className="text-muted-foreground" onClick={() => setExpanded((v) => !v)}>
                {expanded ? <ChevronUp /> : <ChevronDown />}
                <span>{expanded ? '收起' : `更多（${used.length - TAG_NAV_LIMIT}）`}</span>
              </SidebarMenuButton>
            </SidebarMenuItem>
          )}
        </SidebarMenu>
      </SidebarGroupContent>
    </SidebarGroup>
  );
};

function readSidebarOpen(): boolean {
  try {
    return localStorage.getItem(SIDEBAR_OPEN_KEY) !== 'false';
  } catch {
    return true;
  }
}

/**
 * 桌面应用外壳：可折叠侧边栏（shadcn Sidebar，⌘/Ctrl+B）+ 顶栏 + 内容区。
 * 外壳铺满窗口，只有内容区滚动；侧栏折叠状态重启后保持。
 * 主题切换与设置放在侧栏底部；系统日志在「设置 → 通用」里。
 */
export const AppShell: React.FC<AppShellProps> = ({ page, onNavigate, parent, activeTagId, history, children }) => {
  const [open, setOpen] = useState(readSidebarOpen);
  const { theme, toggleTheme } = useTheme();
  const active = parent?.section ?? TOP_LEVEL_OF[page];

  // 页面经 usePageTitle 提供的动态标题；按页面键记录，换页后旧标题自动失效
  const pageRef = useRef(page);
  pageRef.current = page;
  const [dynamicTitle, setDynamicTitle] = useState<{ page: PageKey; title: string } | null>(null);
  const setPageTitle = useCallback((t: string | null) => {
    setDynamicTitle(t ? { page: pageRef.current, title: t } : null);
  }, []);
  const currentTitle = (dynamicTitle?.page === page ? dynamicTitle.title : null) ?? PAGE_TITLE[page];
  const isSubPage = active !== page;

  // 进入、离开一个页面时，它已结束的任务、AI 老师答完的对话算看过（侧边栏上的完成标记消失）
  useEffect(() => {
    markNavSeen(active);
    return () => markNavSeen(active);
  }, [active]);

  const handleOpenChange = (value: boolean) => {
    setOpen(value);
    try {
      localStorage.setItem(SIDEBAR_OPEN_KEY, String(value));
    } catch {
      // 存储不可用时只影响下次启动的折叠状态
    }
  };

  return (
    <TooltipProvider delayDuration={300}>
      <SidebarProvider open={open} onOpenChange={handleOpenChange} className="h-svh overflow-hidden">
        <Sidebar collapsible="icon" className="select-none">
          <SidebarHeader>
            <SidebarMenu>
              <SidebarMenuItem>
                <SidebarMenuButton size="lg" tooltip="拼读 Pindu.app" onClick={() => onNavigate('home')}>
                  {/* 品牌标记：沿用图标的主色方块 + 「拼」字（完整图标带文字，缩小后与侧边栏不协调） */}
                  <span
                    aria-hidden
                    className="flex aspect-square size-8 shrink-0 items-center justify-center rounded-lg bg-sidebar-primary text-base leading-none font-bold text-sidebar-primary-foreground"
                  >
                    拼
                  </span>
                  <span className="flex min-w-0 flex-1 items-baseline gap-1.5 truncate">
                    <span className="text-base font-semibold">拼读</span>
                    <span className="text-sm text-muted-foreground">Pindu.app</span>
                  </span>
                </SidebarMenuButton>
              </SidebarMenuItem>
            </SidebarMenu>
          </SidebarHeader>

          <SidebarContent>
            {NAV_GROUPS.map((group, i) => (
              <SidebarGroup key={group.label ?? i}>
                {group.label && <SidebarGroupLabel>{group.label}</SidebarGroupLabel>}
                <SidebarGroupContent>
                  <SidebarMenu>
                    {group.items.map(({ key, label, icon: Icon, jobs }) => (
                      <SidebarMenuItem key={key}>
                        <SidebarMenuButton isActive={active === key} tooltip={label} onClick={() => onNavigate(key)}>
                          <Icon />
                          <span>{label}</span>
                        </SidebarMenuButton>
                        {jobs && <ModuleJobBadge module={jobs} label={label} activePage={active} onNavigate={onNavigate} />}
                        {key === 'tutor' && <TutorActivityBadge current={active === key} onNavigate={onNavigate} />}
                      </SidebarMenuItem>
                    ))}
                  </SidebarMenu>
                </SidebarGroupContent>
              </SidebarGroup>
            ))}
            <TagNav page={page} activeTagId={activeTagId} onNavigate={onNavigate} />
          </SidebarContent>

          <SidebarFooter>
            <SidebarMenu>
              <SidebarMenuItem>
                <SidebarMenuButton tooltip={theme === 'dark' ? '浅色模式' : '深色模式'} onClick={toggleTheme}>
                  {theme === 'dark' ? <Sun /> : <Moon />}
                  <span>{theme === 'dark' ? '浅色模式' : '深色模式'}</span>
                </SidebarMenuButton>
              </SidebarMenuItem>
              <JobsNavItem activePage={active} onNavigate={onNavigate} />
              <SidebarMenuItem>
                <SidebarMenuButton isActive={active === 'settings'} tooltip="设置" onClick={() => onNavigate('settings')}>
                  <Settings />
                  <span>设置</span>
                </SidebarMenuButton>
              </SidebarMenuItem>
            </SidebarMenu>
          </SidebarFooter>
        </Sidebar>

        <SidebarInset className="min-h-0 overflow-hidden">
          <header className="flex h-12 shrink-0 items-center gap-2 border-b px-3 select-none">
            <SidebarTrigger aria-label="折叠侧边栏" />
            {history && (
              <div className="flex items-center">
                <Tooltip>
                  <TooltipTrigger asChild>
                    <Button variant="ghost" size="icon" className="size-7" aria-label="后退" disabled={!history.canBack} onClick={history.onBack}>
                      <ChevronLeft />
                    </Button>
                  </TooltipTrigger>
                  <TooltipContent>后退 ⌘[</TooltipContent>
                </Tooltip>
                <Tooltip>
                  <TooltipTrigger asChild>
                    <Button variant="ghost" size="icon" className="size-7" aria-label="前进" disabled={!history.canForward} onClick={history.onForward}>
                      <ChevronRight />
                    </Button>
                  </TooltipTrigger>
                  <TooltipContent>前进 ⌘]</TooltipContent>
                </Tooltip>
              </div>
            )}
            <Separator orientation="vertical" className="mr-1 data-[orientation=vertical]:h-4" />
            <Breadcrumb>
              <BreadcrumbList>
                {isSubPage && (
                  <>
                    <BreadcrumbItem>
                      <BreadcrumbLink asChild>
                        <button type="button" onClick={() => onNavigate(active)}>
                          {PAGE_TITLE[active]}
                        </button>
                      </BreadcrumbLink>
                    </BreadcrumbItem>
                    <BreadcrumbSeparator />
                  </>
                )}
                {parent?.trail.map((item, i) => (
                  <React.Fragment key={i}>
                    <BreadcrumbItem>
                      <BreadcrumbLink asChild>
                        <button type="button" className="max-w-60 truncate" onClick={item.onClick}>
                          {item.label}
                        </button>
                      </BreadcrumbLink>
                    </BreadcrumbItem>
                    <BreadcrumbSeparator />
                  </React.Fragment>
                ))}
                <BreadcrumbItem>
                  <BreadcrumbPage className="max-w-96 truncate font-medium">{currentTitle}</BreadcrumbPage>
                </BreadcrumbItem>
              </BreadcrumbList>
            </Breadcrumb>
            {/* 快速对话：AI 老师页自己有输入框 */}
            {page !== 'tutor' && (
              <div className="ml-auto">
                <QuickAsk onNavigate={onNavigate} />
              </div>
            )}
          </header>
          <UpdateBanner />
          <div className="min-h-0 flex-1 overflow-y-auto">
            <PageTitleContext.Provider value={setPageTitle}>{children}</PageTitleContext.Provider>
          </div>
        </SidebarInset>
      </SidebarProvider>

    </TooltipProvider>
  );
};
