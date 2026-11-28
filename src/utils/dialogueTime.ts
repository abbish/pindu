/**
 * 对话练习的有效时长（D92）：页面可见、学生最近在操作（打字、点按钮、说话）或老师正在回答时才计时；
 * 离开、切到别的窗口、发呆太久都不算。计时的结果隔一会儿交给后端（计入学习时长）。
 */

/** 多久没操作就不再算在练（毫秒） */
export const IDLE_MS = 2 * 60 * 1000;
/** 两次计时之间最多算多久（电脑休眠醒来时不把整段都算上） */
export const MAX_STEP_MS = 30 * 1000;

/**
 * 从上次计时到现在，这一段该算多少有效时长
 * @param last 上次计时的时刻
 * @param now 现在
 * @param lastActive 学生最近一次操作的时刻
 * @param running 老师正在回答
 * @param visible 页面可见
 */
export function activeStep(last: number, now: number, lastActive: number, running: boolean, visible: boolean): number {
  if (!visible || now <= last) return 0;
  if (!running && now - lastActive > IDLE_MS) return 0;
  return Math.min(now - last, MAX_STEP_MS);
}
