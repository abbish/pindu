import { test } from 'node:test';
import assert from 'node:assert/strict';
import { trimPcm } from './audioPcm.ts';

test('裁录音：只留说话的那一段（16kHz）', () => {
  const pcm = new Int16Array(16000 * 3).map((_, i) => i % 100);
  const kept = trimPcm(pcm, 1000, 2000);
  assert.equal(kept.length, 16000);
  assert.equal(kept[0], pcm[16000]);
  assert.equal(trimPcm(pcm, -500, 99999).length, pcm.length, '超出范围截到两头');
  assert.equal(trimPcm(pcm, 2000, 1000).length, pcm.length, '范围不对时不裁');
});
