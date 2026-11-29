/**
 * 听力材料已经播了几遍（短文编号 → 遍数），按作答存在本机（localStorage），离开再进来、重启应用都接着算。
 * 作答本身还没有存这一项的字段，先存在本机；读不到（存储被清、不可用）时从 0 算。
 */
const key = (attemptId: number) => `pindu:exam-plays:${attemptId}`;

export function loadListenPlays(attemptId: number): Record<number, number> {
  try {
    const raw = window.localStorage.getItem(key(attemptId));
    if (!raw) return {};
    return parseListenPlays(raw);
  } catch {
    return {};
  }
}

export function saveListenPlays(attemptId: number, plays: Record<number, number>): void {
  try {
    window.localStorage.setItem(key(attemptId), JSON.stringify(plays));
  } catch {
    // 存不上只影响离开再进来时的遍数
  }
}

/** 交卷后不再需要 */
export function clearListenPlays(attemptId: number): void {
  try {
    window.localStorage.removeItem(key(attemptId));
  } catch {
    // 忽略
  }
}

/** 解析存下的遍数：只留「正整数编号 → 非负整数」 */
export function parseListenPlays(raw: string): Record<number, number> {
  let data: unknown;
  try {
    data = JSON.parse(raw);
  } catch {
    return {};
  }
  if (!data || typeof data !== 'object' || Array.isArray(data)) return {};
  const out: Record<number, number> = {};
  for (const [k, v] of Object.entries(data as Record<string, unknown>)) {
    const id = Number(k);
    if (Number.isInteger(id) && id > 0 && typeof v === 'number' && Number.isFinite(v) && v >= 0) out[id] = Math.floor(v);
  }
  return out;
}
