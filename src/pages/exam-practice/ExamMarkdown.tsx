import React, { useMemo, useRef } from 'react';
import ReactMarkdown, { type Components } from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { cn } from '@/lib/utils';
import { blankOfCode, layoutMarkdown } from './paper';

export interface ExamMarkdownProps {
  text: string;
  /** 有空位（`[[n]]`）的版式：每个空位怎么显示（输入框 / 回看时的答案） */
  renderBlank?: (n: number) => React.ReactNode;
  className?: string;
}

/**
 * 题目里的 Markdown（写作题目、填空的表格 / 笔记版式）；给了 renderBlank 时把 `[[n]]` 换成对应的空位。
 * 替换空位的组件只建一次（每次渲染新建会被当成另一种组件，空位里的输入框每打一个字就被卸载重建，丢焦点、丢输入），
 * 最新的 renderBlank 经 ref 读取
 */
export const ExamMarkdown: React.FC<ExamMarkdownProps> = ({ text, renderBlank, className }) => {
  const renderRef = useRef(renderBlank);
  renderRef.current = renderBlank;
  const hasBlanks = renderBlank != null;
  const components = useMemo<Components | undefined>(
    () =>
      hasBlanks
        ? {
            code: ({ children, className: codeClass }) => {
              const n = typeof children === 'string' ? blankOfCode(children) : null;
              const render = renderRef.current;
              return n == null || !render ? <code className={codeClass}>{children}</code> : <>{render(n)}</>;
            },
          }
        : undefined,
    [hasBlanks]
  );
  return (
    <div className={cn('markdown-body select-text', className)}>
      <ReactMarkdown remarkPlugins={[remarkGfm]} components={components}>
        {hasBlanks ? layoutMarkdown(text) : text}
      </ReactMarkdown>
    </div>
  );
};
