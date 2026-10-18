import React, { useEffect, useState } from 'react';
import { CREATE_PLAN_EVENT, type NavigateFn } from '@/navigation';
import { CreatePlanDialog } from './CreatePlanDialog';

/** 「新建学习计划」弹窗的宿主（App 级）：收到 openCreatePlan() 就打开；每次打开都是新的一份 */
export const CreatePlanHost: React.FC<{ onNavigate?: NavigateFn }> = ({ onNavigate }) => {
  const [openKey, setOpenKey] = useState<number | null>(null);
  useEffect(() => {
    const open = () => setOpenKey(Date.now());
    window.addEventListener(CREATE_PLAN_EVENT, open);
    return () => window.removeEventListener(CREATE_PLAN_EVENT, open);
  }, []);
  if (openKey === null) return null;
  return <CreatePlanDialog key={openKey} onClose={() => setOpenKey(null)} onNavigate={onNavigate} />;
};
