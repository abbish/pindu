import React from 'react';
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

/** 题目里的 Markdown（写作题目、填空的表格 / 笔记版式）；给了 renderBlank 时把 `[[n]]` 换成对应的空位 */
export const ExamMarkdown: React.FC<ExamMarkdownProps> = ({ text, renderBlank, className }) => {
  const components: Components | undefined = renderBlank
    ? {
        code: ({ children, className: codeClass }) => {
          const n = typeof children === 'string' ? blankOfCode(children) : null;
          return n == null ? <code className={codeClass}>{children}</code> : <>{renderBlank(n)}</>;
        },
      }
    : undefined;
  return (
    <div className={cn('markdown-body select-text', className)}>
      <ReactMarkdown remarkPlugins={[remarkGfm]} components={components}>
        {renderBlank ? layoutMarkdown(text) : text}
      </ReactMarkdown>
    </div>
  );
};
