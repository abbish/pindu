/**
 * 对话练习的语音通话（纯函数，D92 第 12 点）：
 * - 老师的回答分成要朗读的英文与字幕用的中文（最后一行「中：」开头，见 prompts/agent/dialogue_practice.md）；
 * - 边生成边朗读：从还在写的英文里切出已经写完的句子；
 * - 回声判断：麦克风录到的是不是老师自己刚说的话（扬声器外放、回声消除没压干净时）；
 * - 字幕里标出学生用到的目标词。
 */
import type { DialogueUse, DialogueVerdict } from '../types/dialogue';
import { speakableText, wordsOf } from './dialogueTranscript.ts';
import type { ViewTurn } from './tutorTranscript.ts';

/** 中文字幕行的开头（与提示词一致） */
const ZH_LINE = /^\s*中\s*[:：]\s*/;

/** 老师的一段回答 → 朗读的英文（去掉 Markdown 与中文）+ 字幕的中文 */
export function splitReply(text: string): { en: string; zh: string } {
  const en: string[] = [];
  const zh: string[] = [];
  for (const line of text.split('\n')) {
    if (ZH_LINE.test(line)) zh.push(line.replace(ZH_LINE, '').trim());
    else en.push(line);
  }
  return { en: speakableText(en.join('\n')), zh: zh.filter(Boolean).join(' ') };
}

/** 句号不算句末的缩写 */
const ABBREVIATIONS = /\b(?:Mr|Mrs|Ms|Dr|St|vs|etc|e\.g|i\.e)\.$/i;

/**
 * 切成句子。`done` 为 false 时（还在写）最后一段没写完，不算：只返回已经写完的句子。
 * 很短的句子（Wow! / OK.）并到下一句一起读，少几次停顿。
 */
export function spokenSentences(en: string, done: boolean): string[] {
  const out: string[] = [];
  let start = 0;
  const re = /[.!?]+["')\]]*(?=\s|$)/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(en))) {
    const end = m.index + m[0].length;
    // 还在写、句末标点就在最后：可能是「...」或缩写后面还有字，等下一段
    if (!done && end >= en.length) break;
    const piece = en.slice(start, end).trim();
    if (!piece || ABBREVIATIONS.test(piece)) continue;
    out.push(piece);
    start = end;
  }
  if (done) {
    const rest = en.slice(start).trim();
    if (rest) out.push(rest);
  }
  // 太短的并到下一句；写完时剩下的单独成一句。
  // 结果随文字变长只往后加、前面的不变（朗读按已经读了几句接着读）
  const merged: string[] = [];
  let carry = '';
  for (const s of out) {
    const joined = carry ? `${carry} ${s}` : s;
    if (wordsOf(joined).length < 3) carry = joined;
    else {
      merged.push(joined);
      carry = '';
    }
  }
  if (carry && done) merged.push(carry);
  return merged;
}

/** 回声：录到的词有这么多出现在老师的话里（识别会错一两个词） */
const ECHO_IN_SOURCE = 0.85;
/** 回声：和老师的话连着对得上的一段占录到的这么多 */
const ECHO_RUN_SHARE = 0.6;

/**
 * 录到的话是不是老师刚说的（回声）：录到的词几乎都出现在老师这几句里，而且连着对得上的一段占了这句的大部分。
 * 学生插嘴回答时常沿用问题里的词（「I saw monkeys jumping from branch to branch」），但有自己的词、连着的只是一部分，不算回声。
 * 学生复述老师的话（跟我读）也会很像，所以只在老师正在说的时候录到的才用它判断。
 */
export function isEcho(heard: string, spoken: string): boolean {
  const said = wordsOf(heard.toLowerCase());
  if (said.length === 0) return false;
  const source = wordsOf(spoken.toLowerCase());
  if (source.length === 0) return false;
  const vocab = new Set(source);
  if (said.filter((w) => vocab.has(w)).length / said.length < ECHO_IN_SOURCE) return false;
  // 最长的一段：录到的连着几个词，在老师的话里也是连着的
  let run = 0;
  for (let i = 0; i < said.length; i += 1) {
    for (let j = 0; j < source.length; j += 1) {
      let k = 0;
      while (i + k < said.length && j + k < source.length && said[i + k] === source[j + k]) k += 1;
      run = Math.max(run, k);
    }
  }
  return run >= Math.min(3, said.length) && run / said.length >= ECHO_RUN_SHARE;
}

/** 老师在说时录到的一段：noise 没识别出字或像识别模型的幻听 / echo 老师自己的声音 / backchannel 很短的一句（附和，或回声残音被识别出的零星字）/ interrupt 学生真的开口了 */
export type BargeIn = 'noise' | 'echo' | 'backchannel' | 'interrupt';

/** 一个词就算打断的说法（请老师停一下） */
const STOP_WORDS = new Set(['wait', 'stop', 'sorry', 'excuse', 'pardon', 'hold']);
/** 老师在说时，至少几个词才算学生开口（回声消除后的残音常被识别成「I am. / I mean. / By.」这样一两个词的短句，v0.7.0 用户日志） */
const MIN_BARGE_IN_WORDS = 3;

/** 识别结果里同一段词反复出现（「What do, What do you mean」）：识别模型在残音、噪声上的幻听，不是人说的 */
export function looksRepeated(words: string[]): boolean {
  if (words.length < 4) return false;
  const pairs = words.slice(1).map((w, i) => `${words[i]} ${w}`);
  return new Set(pairs).size < pairs.length || new Set(words).size / words.length < 0.6;
}

/**
 * 老师还在说时录到一段话：只有学生真的开口说了话才算打断老师——至少三个词、不是老师的回声、不像识别模型的幻听；
 * 或者以「Wait / Stop / Sorry / Excuse me」开头（请老师停一下）。回声消除后的残音（会被识别成一两个词的短句）、环境声、「OK / yeah」这样的附和都不算。
 * @param heard 识别出的文字
 * @param spoken 老师这一轮读过 / 要读的话
 */
export function bargeIn(heard: string, spoken: string): BargeIn {
  const words = wordsOf(heard.toLowerCase());
  if (words.length === 0) return 'noise';
  if (isEcho(heard, spoken)) return 'echo';
  if (looksRepeated(words)) return 'noise';
  // 请老师停一下（Wait / Sorry, what? / Excuse me）：短也算
  if (STOP_WORDS.has(words[0])) return 'interrupt';
  if (words.length < MIN_BARGE_IN_WORDS) return 'backchannel';
  // 边听边附和（Okay, I see / Got it）：不是要老师停下（v0.7.2 用户日志：老师说到一半被「Okay, I see.」打断）
  if (ACKNOWLEDGEMENTS.has(words.join(' '))) return 'backchannel';
  return 'interrupt';
}

/** 边听边附和的说法（三个词以上也不算打断老师） */
const ACKNOWLEDGEMENTS = new Set(
  [
    'okay i see', 'ok i see', 'oh i see', 'yeah i see', 'yes i see', 'ah i see', 'oh okay i see',
    'i got it', 'okay got it', 'ok got it', 'yeah got it', 'oh got it',
    'that makes sense', 'okay that makes sense', 'oh that makes sense',
    'okay i understand', 'ok i understand', 'yes i understand', 'oh i understand',
    'yeah that is right', "yeah that's right", 'yes that is right', "yes that's right",
    'okay thank you', 'ok thank you', 'oh thank you', 'yeah thank you',
    'uh huh yeah', 'mm hmm yeah', 'yeah yeah yeah', 'okay okay okay',
  ].map((p) => wordsOf(p).join(' '))
);

/** 通话里老师的状态（界面文案见 pages/dialogue/CallStage.tsx） */
export type CallStatus = 'connecting' | 'speaking' | 'listening' | 'thinking' | 'muted' | 'idle';

/**
 * 老师现在的状态。「在想」只在真的等模型的时候：老师的话已经写出来、在准备朗读语音或两句之间，算「正在说」；
 * 在识别学生刚说的话，算「在听你说」。
 */
export function callStatusOf(s: {
  /** 已经接通、老师第一句出了声 */
  greeted: boolean;
  /** 朗读队列在工作（在出声，或在准备下一句的语音） */
  speaking: boolean;
  muted: boolean;
  /** 在识别学生刚说的一段 */
  transcribing: boolean;
  /** 模型在回答 */
  running: boolean;
  /** 麦克风在听 */
  listening: boolean;
}): CallStatus {
  if (!s.greeted) return 'connecting';
  if (s.speaking) return 'speaking';
  if (s.muted) return 'muted';
  if (s.transcribing) return 'listening';
  if (s.running) return 'thinking';
  return s.listening ? 'listening' : 'idle';
}

/** 一段录音是什么时候听到声音的：speaking 老师在说（含句与句之间等语音）/ tail 老师刚说完（余音、回声的尾巴还可能录进来）/ free 轮到学生说 */
export type TakeTiming = 'speaking' | 'tail' | 'free';

/** 老师说完后多久之内听到的声音还要防回声（毫秒） */
export const TAIL_MS = 1500;
/**
 * 老师说完后过了这么久才听到的声音，是学生在回答：回声、余音紧跟着老师的最后一个字（几百毫秒内），
 * 人听完再开口至少要这么久（v0.7.2 用户日志：「Durian.」「Sour.」这样一个词的回答被当成余音丢掉，只好再说一遍）
 */
export const REPLY_GAP_MS = 600;

/**
 * 录到的一段要不要当成学生说的话发出去：
 * - 老师在说时：只有学生真的开口（`bargeIn` 是 interrupt）才发，老师停下；
 * - 老师刚说完、紧跟着听到的：同老师在说时一样严格（余音也会被识别成短句），只多放行短答（Yes / No / OK、两三个词）；
 * - 老师刚说完、隔了 `REPLY_GAP_MS` 以上才听到的：是学生在回答，一个词也发（残音的幻听短句除外）；
 * - 轮到学生说：识别出字就发。
 * @param gapMs 老师说完到听到这段声音隔了多久（tail 时有）
 */
export function takeDecision(
  timing: TakeTiming,
  heard: string,
  spoken: string,
  gapMs?: number
): { send: boolean; kind: BargeIn | 'speech' } {
  if (timing === 'free') return { send: wordsOf(heard.toLowerCase()).length > 0, kind: 'speech' };
  const words = wordsOf(heard.toLowerCase());
  if (timing === 'tail' && gapMs !== undefined && gapMs >= REPLY_GAP_MS) {
    const reply = words.length > 0 && !HALLUCINATIONS.has(words.join(' ')) && !looksRepeated(words);
    return { send: reply, kind: reply ? 'speech' : 'noise' };
  }
  const kind = bargeIn(heard, spoken);
  // 老师刚说完：两三个词的短答（A little / Not really / I think so）照常发，一个词的只认 Yes / No / OK 这类；
  // 回声残音常被识别成的那几句（v0.7.0 / v0.7.1 用户日志）不发
  const answer =
    timing === 'tail' &&
    kind === 'backchannel' &&
    !HALLUCINATIONS.has(words.join(' ')) &&
    (words.length > 1 || ANSWER_WORDS.has(words[0]));
  return { send: kind === 'interrupt' || answer, kind };
}

/** 老师刚说完时，一个词就照常发出去的回答 */
const ANSWER_WORDS = new Set(['yes', 'no', 'yeah', 'yep', 'nope', 'ok', 'okay', 'sure', 'right', 'maybe']);

/** 老师说话时、刚说完时，回声残音常被识别成的短句（用户日志里实际出现过的） */
const HALLUCINATIONS = new Set(['i', 'i am', 'i mean', 'by', 'and', 'the', 'oh', 'well', 'the over', 'because', 'i amyeah']);

/** 识别前留下的那一段：第一次到最后一次听到说话，前后各多留一点（开头、结尾的静音不拿去识别：更快，也少幻听） */
export function speechWindow(voice: { startMs: number; endMs: number } | undefined, durationMs: number): { fromMs: number; toMs: number } | undefined {
  if (!voice) return undefined;
  const fromMs = Math.max(0, voice.startMs - SPEECH_MARGIN_MS);
  const toMs = Math.min(durationMs, voice.endMs + SPEECH_MARGIN_MS);
  return toMs > fromMs ? { fromMs, toMs } : undefined;
}

/** 裁静音时前后多留的（毫秒）：音量检测比实际开口晚一点、说完的尾音也要留 */
const SPEECH_MARGIN_MS = 400;

/** 字幕的一段：普通文字，或学生用到的目标词（带老师的评价） */
export type SubtitlePiece = { text: string; use?: DialogueVerdict | 'used' };

/**
 * 学生的一句 → 字幕片段：标出这一句里用到的目标词（按记录里学生写下的形式找，词组按连着的几个词）。
 * @param uses 这一句（同一个 index）的用词记录
 */
export function markUses(text: string, uses: DialogueUse[]): SubtitlePiece[] {
  type Token = { text: string; start: number; end: number };
  const tokens: Token[] = [];
  const re = /[A-Za-z'’-]+/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(text))) tokens.push({ text: m[0].toLowerCase().replace(/^['’-]+|['’-]+$/g, ''), start: m.index, end: m.index + m[0].length });
  const marks: { start: number; end: number; use: DialogueVerdict | 'used' }[] = [];
  for (const u of uses) {
    const form = wordsOf(u.form.toLowerCase());
    if (form.length === 0) continue;
    for (let i = 0; i + form.length <= tokens.length; i += 1) {
      if (form.every((w, k) => tokens[i + k].text === w)) {
        const start = tokens[i].start;
        const end = tokens[i + form.length - 1].end;
        if (!marks.some((x) => x.start < end && start < x.end)) marks.push({ start, end, use: u.verdict ?? 'used' });
        break;
      }
    }
  }
  marks.sort((a, b) => a.start - b.start);
  const pieces: SubtitlePiece[] = [];
  let at = 0;
  for (const mark of marks) {
    if (mark.start > at) pieces.push({ text: text.slice(at, mark.start) });
    pieces.push({ text: text.slice(mark.start, mark.end), use: mark.use });
    at = mark.end;
  }
  if (at < text.length) pieces.push({ text: text.slice(at) });
  return pieces;
}

/** 通话时长 → 「3:05」 */
export function clock(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(s / 3600);
  const mm = Math.floor((s % 3600) / 60);
  const ss = String(s % 60).padStart(2, '0');
  return h > 0 ? `${h}:${String(mm).padStart(2, '0')}:${ss}` : `${mm}:${ss}`;
}

/** 通话时长 → 「3 分 5 秒」（结束时的弹窗） */
export function durationText(ms: number): string {
  const s = Math.max(0, Math.round(ms / 1000));
  const m = Math.floor(s / 60);
  if (m === 0) return `${s} 秒`;
  return s % 60 === 0 ? `${m} 分钟` : `${m} 分 ${s % 60} 秒`;
}

/** 字幕的一行：老师（朗读的英文 + 中文）/ 学生（识别出的话，`index` 是第几句，用来找用词记录） */
export type CallLine =
  | { key: string; who: 'teacher'; en: string; zh: string; running: boolean }
  | { key: string; who: 'student'; text: string; index: number | null };

/** 对话轮次 → 字幕行（只留说的话；系统提示、工具步骤不显示） */
export function callLines(turns: ViewTurn[]): CallLine[] {
  const lines: CallLine[] = [];
  let index = 0;
  for (const turn of turns) {
    if (turn.role === 'user') {
      if (!turn.pending) index += 1;
      lines.push({ key: turn.key, who: 'student', text: turn.text, index: turn.pending ? null : index });
    } else if (turn.role === 'agent') {
      const { en, zh } = splitReply(turnText(turn));
      if (en || turn.running) lines.push({ key: turn.key, who: 'teacher', en, zh, running: turn.running });
    }
  }
  return lines;
}

/** 老师这一轮里算数的文字段（`at` 是它在 items 里的位置）：和前面某段相同、或是它的开头（还在写）的段落去掉 */
function keptTexts(turn: Extract<ViewTurn, { role: 'agent' }>): { text: string; at: number }[] {
  const kept: { text: string; at: number }[] = [];
  turn.items.forEach((item, at) => {
    if (item.kind !== 'text') return;
    const text = item.text.trim();
    if (!text || kept.some((k) => k.text.startsWith(text))) return;
    kept.push({ text, at });
  });
  return kept;
}

/**
 * 老师这一轮说的全部文字（几段之间夹着工具调用）。
 * 有的模型调用完记录工具后会把刚才的话原样再说一遍：和前面某段相同、或是它的开头（还在写）的段落不算，不读也不显示。
 */
export function turnText(turn: Extract<ViewTurn, { role: 'agent' }>): string {
  return keptTexts(turn)
    .map((k) => k.text)
    .join('\n');
}

/**
 * 老师这一轮要朗读的句子（随回答变长只往后加，前面的不变）。按段切：一段后面已经有别的内容（工具调用、下一段），
 * 或这段已经写出「中：」那一行，这段的英文就写完了，最后一句不用等整轮结束就能读。
 */
export function speechSentences(turn: Extract<ViewTurn, { role: 'agent' }>): string[] {
  return keptTexts(turn).flatMap(({ text, at }) => {
    const done = !turn.running || at < turn.items.length - 1 || text.split('\n').some((line) => ZH_LINE.test(line));
    return spokenSentences(splitReply(text).en, done);
  });
}
