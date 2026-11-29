/**
 * 听力材料已经播了几遍（短文编号 → 遍数）：随作答存库（`ExamAttempt.listenPlays`，保存作答时一起报给后端，
 * 后端只增不减、不超过播放上限）。早先的版本存在本机（localStorage，键 `pindu:exam-plays:<作答编号>`），
 * 打开旧作答时取两者中较大的合进作答，存上后删掉本机的键。
 */
const legacyKey = (attemptId: number) => `pindu:exam-plays:${attemptId}`;

/** 读早先存在本机的遍数；没有（或存储不可用）时为 null */
export function loadLegacyListenPlays(attemptId: number): Record<number, number> | null {
  try {
    const raw = window.localStorage.getItem(legacyKey(attemptId));
    return raw ? parseListenPlays(raw) : null;
  } catch {
    return null;
  }
}

/** 本机的遍数已经合进作答并存上：删掉 */
export function clearLegacyListenPlays(attemptId: number): void {
  try {
    window.localStorage.removeItem(legacyKey(attemptId));
  } catch {
    // 删不掉也没关系：下次打开再取较大的合进去，结果一样
  }
}

/** 两份遍数合在一起：每篇取较大的 */
export function mergeListenPlays(a: Record<number, number>, b: Record<number, number>): Record<number, number> {
  const out: Record<number, number> = { ...a };
  for (const [k, v] of Object.entries(b)) {
    const id = Number(k);
    out[id] = Math.max(out[id] ?? 0, v);
  }
  return out;
}

/** 解析存下的遍数：只留「正整数编号 → 非负整数」 */
export function parseListenPlays(raw: string): Record<number, number> {
  let data: unknown;
  try {
    data = JSON.parse(raw);
  } catch {
    return {};
  }
  return sanitizeListenPlays(data);
}

/** 只留「正整数编号 → 非负整数」（作答里带回来的也过一遍，读到不合规的值不至于算错） */
export function sanitizeListenPlays(data: unknown): Record<number, number> {
  if (!data || typeof data !== 'object' || Array.isArray(data)) return {};
  const out: Record<number, number> = {};
  for (const [k, v] of Object.entries(data as Record<string, unknown>)) {
    const id = Number(k);
    if (Number.isInteger(id) && id > 0 && typeof v === 'number' && Number.isFinite(v) && v >= 0) out[id] = Math.floor(v);
  }
  return out;
}

/** 要报给后端的遍数：去掉还没确认播出来的那一遍（第一句还没播完，播不出来会退回，不能先存上） */
export function committedListenPlays(used: Record<number, number>, pending: Record<number, number>): Record<number, number> {
  const out: Record<number, number> = {};
  for (const [k, v] of Object.entries(used)) {
    const id = Number(k);
    const n = v - (pending[id] ?? 0);
    if (n > 0) out[id] = n;
  }
  return out;
}
