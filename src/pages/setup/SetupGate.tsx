import React, { useEffect, useState } from 'react';
import { apiClient } from '@/api/client';
import { refreshSetupStatus } from '@/hooks/useSetupStatus';

/**
 * 首次打开：向导还没结束过、也还没连上 AI 服务 → 先进设置向导。
 * 判断完才渲染应用，避免先闪一下首页；读不到状态时照常进首页。
 */
export const SetupGate: React.FC<{ onNeedsSetup: () => void; children: React.ReactNode }> = ({ onNeedsSetup, children }) => {
  const [checked, setChecked] = useState(false);
  useEffect(() => {
    let alive = true;
    // 同时放进全局的设置现状（需要 AI 的入口、「完成设置」清单用）
    refreshSetupStatus().then((status) => {
      if (!alive) return;
      if (status && !status.record.completedAt && !status.ai.ready) onNeedsSetup();
      if (!status) apiClient.log('WARN', 'setup', '读不到设置状态，跳过设置向导');
      setChecked(true);
    });
    return () => {
      alive = false;
    };
    // 只在启动时判断一次
  }, []);
  return checked ? <>{children}</> : null;
};
