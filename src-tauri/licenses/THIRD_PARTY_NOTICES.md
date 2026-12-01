# 第三方组件

拼读（Pindu.app）的视频库随应用附带下列开源组件，作为独立程序 `ffmpeg` / `ffprobe` 调用（与主程序同目录）。

| 组件 | 版本 | 许可证 | 源码 |
|---|---|---|---|
| FFmpeg | 9.0.2 | LGPL-2.1-or-later（`ffmpeg-LGPL-2.1.txt`） | https://ffmpeg.org/releases/ffmpeg-9.0.2.tar.xz |
| dav1d | 1.5.4 | BSD-2-Clause（`dav1d-BSD-2-Clause.txt`） | https://downloads.videolan.org/pub/videolan/dav1d/1.5.4/dav1d-1.5.4.tar.xz |
| OpenH264（仅 Linux 版） | 2.6.0 | BSD-2-Clause（`openh264-BSD-2-Clause.txt`） | https://github.com/cisco/openh264/archive/refs/tags/v2.6.0.tar.gz |

FFmpeg 按 LGPL 编译（未启用 GPL 与 nonfree 组件），源码未作修改。编译配置与步骤见
https://github.com/abbish/pindu/tree/main/scripts/ffmpeg （`build.sh`、`sources.json`）。
你可以用上述源码与脚本自行编译，并替换应用目录中的 `ffmpeg` / `ffprobe`。

## 词典数据

单词变形识别（went → go、children → child 等）使用 WordNet 的词表与不规则变形表，内置在应用中。

| 数据 | 版本 | 许可证 | 来源 |
|---|---|---|---|
| WordNet | 3.0 | WordNet 3.0 License（`WordNet-3.0-LICENSE.txt`） | https://wordnetcode.princeton.edu/3.0/WordNet-3.0.tar.gz |

WordNet 3.0 Copyright 2006 by Princeton University. All rights reserved. 只取用了四个词性的单词表（index.*）与不规则变形表（*.exc），生成方式见 `scripts/lemma/build.mjs`。

## PDF 与图片读取

导入 PDF、图片等素材时，内置 AI 助手用下列组件读取 PDF 文字与渲染页面（编译进 AI 助手程序）。

| 组件 | 版本 | 许可证 | 来源 |
|---|---|---|---|
| PDFium（WebAssembly 版） | 随 @hyzyla/pdfium 3.0.0 | BSD-3-Clause 与 Apache-2.0（`pdfium-LICENSE.txt`） | https://pdfium.googlesource.com/pdfium/ |
| @hyzyla/pdfium | 3.0.0 | MIT（`hyzyla-pdfium-MIT.txt`） | https://github.com/hyzyla/pdfium |
| fast-png | 8.0.0 | MIT（`fast-png-MIT.txt`） | https://github.com/image-js/fast-png |

## 字幕识别

视频没有字幕时，在本机识别英文语音生成字幕，作为独立程序 `whisper-cli` 调用（与主程序同目录）；识别模型第一次使用时下载。

| 组件 | 版本 | 许可证 | 来源 |
|---|---|---|---|
| whisper.cpp（含 ggml） | 1.9.4 | MIT（`whisper.cpp-MIT.txt`） | https://github.com/ggml-org/whisper.cpp/archive/refs/tags/v1.9.4.tar.gz |
| Whisper small.en 模型（ggml 格式） | — | MIT（OpenAI Whisper） | https://huggingface.co/ggerganov/whisper.cpp |

编译方式见 https://github.com/abbish/pindu/tree/main/scripts/whisper （`prepare.mjs`、`sources.json`）。

## 发音评估

单词练习「看 · 说」等处在本机评估发音（录音不上传）。评估模型第一次使用时下载，其余内置在应用中。

| 组件 | 版本 | 许可证 | 来源 |
|---|---|---|---|
| ONNX Runtime | 微软官方预编译库随应用分发：Apple 芯片与 Windows 1.28.3，Intel Mac 1.23.2 | MIT（`onnxruntime-MIT.txt`） | https://github.com/microsoft/onnxruntime |
| ZIPA small CTC 音素识别模型（int8 ONNX） | zipa-small-crctc-500k | CC-BY-4.0 | https://huggingface.co/anyspeech/zipa-small-crctc-500k |
| CMU 发音词典 | cmudict（2015 版起） | BSD-2-Clause（`cmudict-BSD-2-Clause.txt`） | https://github.com/cmusphinx/cmudict |

ZIPA：Zhu et al., *ZIPA: A family of efficient models for multilingual phone recognition*, ACL 2025。
打分模型由 speechocean762（Apache-2.0，https://huggingface.co/datasets/mispeech/speechocean762）训练得到。

## 语音输入

对 AI 老师说话、开放题用英语说时，在本机把录音转成文字（录音不上传）。模型第一次使用时下载；推理用上面的 ONNX Runtime。

| 组件 | 版本 | 许可证 | 来源 |
|---|---|---|---|
| SenseVoiceSmall 语音识别模型（int8 ONNX，sherpa-onnx 导出） | sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17 | FunASR 模型开源许可协议 1.1 | https://huggingface.co/FunAudioLLM/SenseVoiceSmall |

SenseVoiceSmall 由阿里巴巴通义实验室（FunAudioLLM，iic）发布，许可协议见 https://github.com/modelscope/FunASR/blob/main/MODEL_LICENSE ；
ONNX 导出与前后处理参照 sherpa-onnx（Apache-2.0，https://github.com/k2-fsa/sherpa-onnx）。

## 本机朗读声音

不连语音服务也能朗读单词和句子（在本机合成，文字不上传）。模型、音色与读音词典第一次使用时下载；推理用上面的 ONNX Runtime，读音词典之外的词用上面的 CMU 发音词典。

| 组件 | 版本 | 许可证 | 来源 |
|---|---|---|---|
| Kokoro-82M 语音合成模型（int8 ONNX）与音色 | Kokoro-82M v1.0（onnx-community 导出，1939ad2） | Apache-2.0（`Apache-2.0.txt`） | https://huggingface.co/hexgrad/Kokoro-82M |
| misaki 英文读音词典（美音、英音） | e820629 | Apache-2.0（`Apache-2.0.txt`） | https://github.com/hexgrad/misaki |
