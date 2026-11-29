import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ArrowUp, Captions, CaptionsOff, Download, Keyboard, Lightbulb, Loader2, Mic, MicOff } from 'lucide-react';
import { PracticeFrame } from '@/components/PracticeFrame';
import { PageError } from '@/components/PageError';
import { InlineError } from '@/components/InlineError';
import { jobPercent } from '@/components/Jobs';
import { openMicrophoneSettings } from '@/components/MicProblem';
import { useToast } from '@/components';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { useAudioPlayer } from '@/hooks/useAudioPlayer';
import { useImeGuard } from '@/hooks/useImeGuard';
import { usePronunciation } from '@/hooks/usePronunciation';
import type { Take } from '@/hooks/useRecorder';
import { dialogueService } from '@/services/dialogueService';
import { dictationService } from '@/services/dictationService';
import type { NavigateFn, RouteParams } from '@/navigation';
import type { DialogueSession } from '@/types/dialogue';
import { readReply, readSentence } from '@/utils/dialogueTranscript';
import { callLines, clock, durationText, isEcho, speechSentences } from '@/utils/callSpeech';
import { recordingToPcmBase64 } from '@/utils/audioPcm';
import { formatBytes } from '@/utils/fileSize';
import { notifyGrowthChanged } from '@/utils/badges';
import { useDialogue } from './dialogue/useDialogue';
import { useActiveTime } from './dialogue/useActiveTime';
import { useSpeechQueue } from './dialogue/useSpeechQueue';
import { useCallMic } from './dialogue/useCallMic';
import { useDictationModel } from './dialogue/useDictationModel';
import { CallStage, type CallStatus } from './dialogue/CallStage';
import { SummaryView } from './dialogue/SummaryView';

/** 字幕开关（偏好存在本机） */
const SUBTITLE_KEY = 'dialogue.subtitles';

type Props = RouteParams['dialogue-practice'] & { onNavigate: NavigateFn };

/** call 通话中 / ended 刚挂断（问要不要小结）/ summary 小结（含回看以前的练习） */
type Phase = 'call' | 'ended' | 'summary';

/**
 * 对话练习（D92）：像跟 AI 老师打语音电话。进来就接通（练习词汇按学习情况自动挑，玩法由老师定）；
 * 学生直接说，停顿后自动发出（本机语音识别），老师的话一句句朗读、字幕显示在下面，学生可以打断老师。
 * 结束后问要不要让老师总结；不总结也照常记下时长与练习（徽章按记录算，不看小结）。
 * 带 `dialogueId` 时回看那一次（小结，没有时可以补一份）。
 */
export const DialoguePracticePage: React.FC<Props> = ({ kind, refId, dialogueId, summary: returnSummary, onNavigate }) => {
  const toast = useToast();
  const audio = useAudioPlayer();
  const chat = useDialogue();
  const speech = useSpeechQueue(audio);
  const model = useDictationModel();
  const pron = usePronunciation();
  const ime = useImeGuard();

  const [phase, setPhase] = useState<Phase>(dialogueId ? 'summary' : 'call');
  const [startError, setStartError] = useState<string | null>(null);
  const [muted, setMuted] = useState(false);
  const [subtitles, setSubtitles] = useState(() => localStorage.getItem(SUBTITLE_KEY) !== '0');
  const [typing, setTyping] = useState(false);
  const [draft, setDraft] = useState('');
  const [note, setNote] = useState<string | null>(null);
  const [callStart, setCallStart] = useState<number | null>(null);
  const [now, setNow] = useState(() => Date.now());
  const [callMs, setCallMs] = useState<number | undefined>(undefined);
  const [summarizing, setSummarizing] = useState(false);
  const [summaryError, setSummaryError] = useState<string | null>(null);
  const [ending, setEnding] = useState(false);
  /** 回看以前的一次（带 dialogueId 进来）；「再练一次」后变成新的通话 */
  const [reviewing, setReviewing] = useState(Boolean(dialogueId));
  /** 这一轮老师的话读到了第几句 */
  const spoken = useRef<{ key: string | null; count: number }>({ key: null, count: 0 });
  /** 请老师总结时收到过几次「开始回答」：之后又开始过一轮、这一轮结束了还没有小结就是没做成 */
  const summaryAskedAt = useRef<number | null>(null);
  /** 这次通话已经提示过朗读不了（语音服务没配好时每句都会失败，只提示一次） */
  const ttsWarned = useRef(false);

  const record = chat.record;
  const running = chat.transcript.running;
  const turns = chat.turns;
  const ask = chat.transcript.asks[0] ?? null;
  const reading = ask ? readSentence(ask.title) : null;
  const lines = useMemo(() => callLines(turns), [turns]);
  const lastTurn = turns[turns.length - 1];
  const suggestions = lastTurn?.role === 'agent' && !lastTurn.running ? lastTurn.suggestions : [];

  // 进来就接通（StrictMode 下 effect 会跑两次：只开始一次）
  const started = useRef(false);
  const begin = useCallback(async () => {
    setStartError(null);
    setPhase('call');
    setCallMs(undefined);
    spoken.current = { key: null, count: 0 };
    ttsWarned.current = false;
    const result = await chat.start({ kind, refId });
    if (!result.ok) {
      setStartError(result.error);
      return;
    }
    setCallStart(Date.now());
  }, [chat.start, kind, refId]);
  useEffect(() => {
    if (started.current) return;
    started.current = true;
    if (dialogueId) void chat.open(dialogueId);
    else void begin();
  }, []);

  // 通话计时
  useEffect(() => {
    if (phase !== 'call' || !callStart) return;
    const t = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(t);
  }, [phase, callStart]);

  // 提示一闪而过
  useEffect(() => {
    if (!note) return;
    const t = setTimeout(() => setNote(null), 4000);
    return () => clearTimeout(t);
  }, [note]);
  useEffect(() => {
    if (!speech.error) return;
    if (!ttsWarned.current) {
      ttsWarned.current = true;
      toast.showError('无法朗读老师的话', `${speech.error}。字幕照常显示。`);
    }
    speech.clearError();
  }, [speech.error]);

  // 练习结束时：徽章、学习时长可能变了（「对话」徽章升级时弹出庆祝）
  const status = record?.status;
  const wasActive = useRef(false);
  useEffect(() => {
    if (status === 'active') wasActive.current = true;
    else if (status === 'completed' && wasActive.current) {
      wasActive.current = false;
      notifyGrowthChanged();
    }
  }, [status]);

  // 老师的话：写完一句读一句
  useEffect(() => {
    if (phase !== 'call' || reviewing || ending) return;
    const last = turns[turns.length - 1];
    if (!last || last.role !== 'agent') return;
    if (spoken.current.key !== last.key) {
      spoken.current = { key: last.key, count: 0 };
      speech.newTurn();
    }
    const sentences = speechSentences(last);
    if (sentences.length > spoken.current.count) {
      speech.push(sentences.slice(spoken.current.count));
      spoken.current.count = sentences.length;
    }
  }, [turns, phase, ending]);

  const inCall = phase === 'call' && Boolean(record) && !reviewing && !ending;
  const inCallRef = useRef(inCall);
  inCallRef.current = inCall;
  // 有效时长：通话中老师在想、真的在出声，或学生最近在说时计时，计入学习时长。
  // 等学生跟读（老师在等回答）、朗读停住时不算「老师在忙」，学生没动静就不再计时
  const teacherBusy = (running && ask === null) || speech.sounding;
  const touch = useActiveTime(inCall ? (record?.id ?? null) : null, teacherBusy);

  /** 学生说的一句（说的或打的字）：停下老师，发出去 */
  const say = useCallback(
    async (text: string): Promise<boolean> => {
      // 挂断时还在说的那句：不发
      if (!inCallRef.current) return false;
      speech.stop();
      if (chat.transcript.running) await chat.stop();
      return chat.send(text);
    },
    [speech.stop, chat.transcript.running, chat.stop, chat.send]
  );

  /** 录音 → 文字；识别不了时提示并让老师接着说，返回 null */
  const transcribe = useCallback(
    async (take: Take): Promise<string | null> => {
      try {
        const r = await dictationService.transcribe(await recordingToPcmBase64(take.url), 'en');
        if (!r.success) {
          if (r.code === 'NOT_FOUND') model.lost();
          setNote(r.error);
          speech.resume();
          return null;
        }
        return r.data.trim();
      } catch {
        setNote('录音读不出来，再说一遍');
        speech.resume();
        return null;
      }
    },
    [model.lost, speech.resume]
  );

  /** 学生说完一段 */
  const onTake = useCallback(
    async (take: Take, overlap: boolean) => {
      // 已经挂断（结束时正好录完、或识别期间挂断）：丢掉
      if (!inCallRef.current) return;
      touch();
      // 老师请他跟读：这段按要读的句子评分，结果交回给老师
      if (ask && reading !== null) {
        // 老师还没说完时录到的：可能是老师自己的声音（回声），是就让老师接着说
        if (overlap) {
          const heard = await transcribe(take);
          if (heard === null) return;
          if (!heard || isEcho(heard, speech.spokenText())) {
            speech.resume();
            return;
          }
        }
        if (!inCallRef.current) return;
        speech.stop();
        let reply: string;
        if (pron.enabled && pron.ready) {
          const r = await pron.assess(take.url, reading);
          reply = r ? readReply(r.score, r.words) : '学生读了，但这次没能评分（可能没听清）';
        } else {
          reply = '学生读了，这台电脑没有开发音评估，没有评分';
        }
        if (!inCallRef.current) return;
        await chat.answer({ value: reply });
        return;
      }
      const text = await transcribe(take);
      if (text === null) return;
      // 没听清，或录到的是老师自己的声音（回声）：老师接着说
      if (!text || (overlap && isEcho(text, speech.spokenText()))) {
        if (!text) setNote('没听清，再说一遍');
        speech.resume();
        return;
      }
      await say(text);
    },
    [touch, ask, reading, pron.enabled, pron.ready, pron.assess, chat.answer, transcribe, speech.stop, speech.resume, speech.spokenText, say]
  );

  /** 不读老师请他读的那句 */
  const skipReading = () => {
    touch();
    void chat.answer({ cancelled: true });
  };

  const mic = useCallMic({
    active: inCall && model.ready === true,
    listen: record?.status !== 'completed' && (speech.speaking || !running || ask !== null),
    mute: muted,
    speaking: speech.speaking,
    onHeard: () => {
      touch();
      speech.pause();
    },
    // 打断了老师、这段却没用上（太短、静音丢掉）：老师接着说
    onDropped: () => speech.resume(),
    onTake,
  });

  // 老师自己收尾（交了小结、道了别）：读完最后一句就挂断，直接看小结
  useEffect(() => {
    if (phase === 'call' && record?.summary && record.status === 'completed' && !running && !speech.speaking && !reviewing) {
      setCallMs(callStart ? Date.now() - callStart : undefined);
      setPhase('summary');
    }
  }, [phase, record?.summary, record?.status, running, speech.speaking]);

  // 请老师总结：等小结交来；这次请求之后开始的那一轮结束了还没有，就是没做成
  // （挂断时被停的那一轮可能晚一点才报结束，那不算）
  useEffect(() => {
    if (!summarizing) return;
    if (record?.summary) setSummarizing(false);
    else if (!running && summaryAskedAt.current !== null && chat.starts > summaryAskedAt.current) {
      setSummarizing(false);
      setSummaryError('AI 老师这次没有交小结，可以再试一次');
    }
  }, [summarizing, record?.summary, running, chat.starts]);

  const summarize = async () => {
    setSummaryError(null);
    summaryAskedAt.current = chat.starts;
    setSummarizing(true);
    setPhase('summary');
    if (!(await chat.act('finish'))) setSummarizing(false);
  };

  // 离开页面：关掉这次练习的 AI 进程（挂断时已经关了；老师正在总结时后端留着它）
  const recordId = useRef<string | null>(null);
  recordId.current = record?.id ?? null;
  useEffect(
    () => () => {
      if (recordId.current) void dialogueService.close(recordId.current);
    },
    []
  );

  const exit = () => {
    speech.stop();
    if (returnSummary) onNavigate('today-summary', returnSummary);
    else if (kind === 'word_book') onNavigate('wordbook-detail', { id: refId });
    else onNavigate('passage-detail', { passageId: refId });
  };

  /** 结束通话：停下老师，记为已结束；说过话的问要不要小结 */
  const endCall = async () => {
    if (!record) return exit();
    setEnding(true);
    speech.stop();
    const result = await dialogueService.end(record.id);
    // 挂断期间老师的话可能刚到：不再读
    speech.stop();
    setEnding(false);
    if (!result.success) return toast.showError('无法结束通话', result.error);
    chat.setRecord(result.data);
    setCallMs(callStart ? Date.now() - callStart : undefined);
    if (result.data.sentences === 0) return exit();
    setPhase('ended');
  };

  const leave = () => {
    // 通话中点 ×：和「结束」一样
    if (inCall && record?.status !== 'completed') void endCall();
    else exit();
  };

  const sendTyped = async () => {
    const text = draft.trim();
    if (!text) return;
    touch();
    setDraft('');
    if (!(await say(text))) setDraft(text);
  };

  const toggleSubtitles = () => {
    setSubtitles((on) => {
      localStorage.setItem(SUBTITLE_KEY, on ? '0' : '1');
      return !on;
    });
  };

  const title = record?.title;
  const center = (
    <div className="flex min-w-0 items-center gap-3 text-sm">
      <span className="truncate font-medium">{title ? `《${title}》` : '对话练习'}</span>
      {phase === 'call' && callStart && <span className="tabular-nums text-muted-foreground">{clock(now - callStart)}</span>}
    </div>
  );

  if (startError) {
    return (
      <PracticeFrame onExit={exit} center={center}>
        <div className="mx-auto mt-10 max-w-2xl px-6">
          <PageError title="无法开始对话练习" message={startError} onRetry={() => void begin()} back={{ label: '返回', onClick: exit }} />
        </div>
      </PracticeFrame>
    );
  }

  if (phase === 'summary') {
    return (
      <PracticeFrame onExit={exit} center={center}>
        {record ? (
          <SummaryView
            record={record}
            audio={audio}
            durationMs={callMs}
            summarizing={summarizing}
            summaryError={summaryError}
            onSummarize={() => void summarize()}
            onAgain={() => {
              chat.reset();
              setReviewing(false);
              setSummaryError(null);
              void begin();
            }}
            onExit={exit}
          />
        ) : (
          <div className="flex h-64 items-center justify-center text-muted-foreground">
            <Loader2 className="size-5 animate-spin" />
          </div>
        )}
      </PracticeFrame>
    );
  }

  const callStatus: CallStatus = !record
    ? 'connecting'
    : speech.sounding
      ? 'speaking'
      : muted
        ? 'muted'
        : reading !== null && !speech.speaking && !mic.busy
          ? // 等学生跟读：老师在听，不是在想
            mic.listening
            ? 'listening'
            : 'idle'
          : running || speech.speaking || mic.busy
            ? 'thinking'
            : mic.listening
              ? 'listening'
              : 'idle';

  // 语音输入用不了（没下载模型 / 这台电脑不支持 / 麦克风打不开）：引导或改用打字
  const needModel = model.supported && model.ready === false;
  const micBlocked = !model.supported || needModel || Boolean(mic.error);
  const showKeyboard = typing || micBlocked;

  return (
    <PracticeFrame onExit={leave} exitLabel="结束" center={center}>
      <div className="flex h-full flex-col">
        <div className="min-h-0 flex-1">
          <CallStage
            status={callStatus}
            level={mic.level}
            lines={lines}
            uses={record?.uses ?? []}
            subtitles={subtitles}
            reading={reading}
            onSkipReading={skipReading}
            suggestions={suggestions}
            note={note}
          />
        </div>

        {needModel && (
          <div className="mx-auto mb-3 flex w-full max-w-xl flex-col gap-2 rounded-xl border bg-muted/30 p-4 text-sm">
            <div>说话前需要先下载语音输入模型（{formatBytes(model.modelBytes)}），在本机识别你说的英语。下载好以前可以先打字。</div>
            <div className="flex justify-end">
              <Button size="sm" disabled={Boolean(model.downloading)} onClick={() => void model.download()}>
                {model.downloading ? <Loader2 className="animate-spin" /> : <Download />}
                {model.downloading ? `正在下载 ${Math.floor(jobPercent(model.downloading))}%` : '下载'}
              </Button>
            </div>
            {model.error && <InlineError title="无法下载">{model.error}</InlineError>}
          </div>
        )}
        {mic.error && (
          <div className="mx-auto mb-3 w-full max-w-xl">
            <InlineError
              title="麦克风打不开"
              actions={
                <div className="flex gap-2">
                  {mic.problem === 'denied' && (
                    <Button size="sm" variant="outline" onClick={openMicrophoneSettings}>
                      打开系统设置
                    </Button>
                  )}
                  <Button size="sm" variant="outline" onClick={mic.retry}>
                    重试
                  </Button>
                </div>
              }
            >
              {mic.error}
            </InlineError>
          </div>
        )}

        {showKeyboard && (
          <div className="mx-auto mb-3 flex w-full max-w-xl items-center gap-2">
            <Input
              autoFocus
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && !ime.isImeEnter(e)) {
                  e.preventDefault();
                  void sendTyped();
                }
              }}
              {...ime.compositionHandlers}
              placeholder="用英语打字回答"
              disabled={!record}
            />
            <Button size="icon" aria-label="发送" disabled={!draft.trim() || !record} onClick={() => void sendTyped()}>
              <ArrowUp />
            </Button>
          </div>
        )}

        <div className="flex shrink-0 items-center justify-center gap-4 pb-8 pt-2">
          <Button
            variant={muted ? 'secondary' : 'outline'}
            size="icon"
            className="size-12 rounded-full"
            disabled={micBlocked}
            aria-label={muted ? '取消静音' : '静音'}
            title={muted ? '取消静音' : '静音'}
            onClick={() => setMuted((m) => !m)}
          >
            {muted ? <MicOff /> : <Mic />}
          </Button>
          <Button
            variant="outline"
            size="icon"
            className="size-12 rounded-full"
            disabled={!record || running}
            aria-label="提示"
            title="提示"
            onClick={() => {
              touch();
              speech.stop();
              void chat.act('hint');
            }}
          >
            <Lightbulb />
          </Button>
          <Button
            variant="outline"
            size="icon"
            className="size-12 rounded-full"
            aria-label={subtitles ? '关闭字幕' : '打开字幕'}
            title={subtitles ? '关闭字幕' : '打开字幕'}
            onClick={toggleSubtitles}
          >
            {subtitles ? <Captions /> : <CaptionsOff />}
          </Button>
          {!micBlocked && (
            <Button
              variant={typing ? 'secondary' : 'outline'}
              size="icon"
              className="size-12 rounded-full"
              aria-label="打字"
              title="打字"
              onClick={() => setTyping((t) => !t)}
            >
              <Keyboard />
            </Button>
          )}
          <Button variant="destructive" className="h-12 rounded-full px-8" disabled={ending} onClick={() => void endCall()}>
            {ending && <Loader2 className="animate-spin" />}
            结束
          </Button>
        </div>
      </div>

      <EndDialog
        open={phase === 'ended'}
        record={record}
        durationMs={callMs}
        onSkip={exit}
        onSummarize={() => void summarize()}
      />
    </PracticeFrame>
  );
};

/** 挂断后：这次通话多长，要不要让老师总结 */
const EndDialog: React.FC<{
  open: boolean;
  record: DialogueSession | null;
  durationMs?: number;
  onSkip: () => void;
  onSummarize: () => void;
}> = ({ open, record, durationMs, onSkip, onSummarize }) => (
  <Dialog open={open} onOpenChange={(o) => !o && onSkip()}>
    <DialogContent className="sm:max-w-md" showCloseButton={false}>
      <DialogHeader>
        <DialogTitle>通话已结束</DialogTitle>
        <DialogDescription>
          {durationMs ? `通话 ${durationText(durationMs)}` : ''}
          {record ? `${durationMs ? '，' : ''}你说了 ${record.sentences} 句。` : ''}
        </DialogDescription>
      </DialogHeader>
      <p className="text-sm">要让 AI 老师总结一下这次对话吗？</p>
      <DialogFooter>
        <Button variant="outline" onClick={onSkip}>
          不用了
        </Button>
        <Button onClick={onSummarize}>总结一下</Button>
      </DialogFooter>
    </DialogContent>
  </Dialog>
);
