/** 听写（词汇本）的顺序：按原顺序，或打乱（Fisher–Yates；random 可注入，便于测试） */
export function dictationOrder<T>(items: readonly T[], shuffle: boolean, random: () => number = Math.random): T[] {
  const out = [...items];
  if (!shuffle) return out;
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(random() * (i + 1));
    [out[i], out[j]] = [out[j], out[i]];
  }
  return out;
}
