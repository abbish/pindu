# Pindu.app (拼读)

[中文](./README.md) · [Install](./INSTALL.md) · [Security & privacy](./SECURITY.md)

**Turn the English around you into resources you can study, practise and review every day.**

Pindu is a desktop English learning tool that turns text, documents, local videos and subtitles into study materials for vocabulary, reading, listening, spelling, shadowing and review.

Available for macOS and Windows. No account is required. See [usage costs](#usage-costs) for fees and the [installation guide](./INSTALL.md) (Chinese) for setup.

> The user interface is currently available in Simplified Chinese only.

The home page brings together daily tasks, study plans and learning progress, with a shortcut to resume unfinished practice. It also shows how many words you know, weekly study time and vocabulary growth, this week's goal, your badges, and the AI tutor's observations and suggestions based on your learning record.

![Home](docs/screenshots/home.png)

## Features

### Vocabulary and phonics

Manage words and phrases, extract vocabulary from text, documents and images, or generate it for your learning needs. Word cards provide IPA, syllables, phonics, meanings and graded example sentences. You can also take word-by-word dictation and check your answers.

![Vocabulary book and word card](docs/screenshots/wordbook.png)

### Document import and reading

Import text, PDFs, Word files or images. Keep the original text and existing translations while adding sentence translations and vocabulary. Preview and edit the content before importing.

![Document import](docs/screenshots/import.png)

The reader supports sentence playback and shadowing, listening with the text hidden, vocabulary recall, word lookup and adding selected words. Generate practice passages from vocabulary or topics, and adjust the reading voice, style and speed.

![Passage reader](docs/screenshots/passage.png)

Sentence analysis explains sentence patterns, constituents, grammar, phrases and pronunciation, with an option to ask the AI tutor follow-up questions.

![Sentence analysis](docs/screenshots/sentence.png)

### Reading, listening and vocabulary comprehension

Create separate reading and listening question sets for each passage, with cloze, multiple-choice, true/false and open questions. Listening practice supports sentence replay and slower playback. An answer card shows your progress and lets you jump to any question. Unsubmitted answers are saved automatically so you can leave and continue later.

![Listening practice](docs/screenshots/listening.png)

Vocabulary comprehension uses English definitions, matching, meaning in context, synonym substitution and sentence completion. It works with vocabulary books, passages and scene clips. After submitting, review your score and explanations or ask the AI tutor for feedback.

![Vocabulary comprehension and answer card](docs/screenshots/vocabulary-practice.png)

### Video learning

Import local videos with automatically detected external or embedded subtitles. If English subtitles are missing, speech can be transcribed on your computer. Create bilingual dialogue and scene clips, with previews, clip range adjustments, subtitle reorganization and timing corrections in the editor. Videos up to five minutes long can become a single scene clip.

![Video clip editor](docs/screenshots/editor.png)

Scene clips offer four practice modes: understand (an AI teacher walks through the clip section by section), blind listening (optionally with the picture hidden), speaking (sentence-by-sentence with pronunciation scoring, or shadowing along with the original audio) and intensive listening (fill in key words sentence by sentence). Passage playback and listening questions can use the original video audio or AI-generated speech.

![Scene clip study](docs/screenshots/clip-study.png)

### Mock exams

Create a mock exam in the exam library: name the exam to model (such as IELTS Academic, CET-4 or the zhongkao), the skills to test, difficulty, topics and other requirements, and optionally include your own passages, scene clips and vocabulary books. The AI first describes how it understands the exam (sections, question types, number of questions, timing and scoring); confirm or correct it before questions are generated. Upload a sample paper (PDF, scan, photo or Word) to follow its structure, copy the structure of an existing exam, or add existing question sets.

To take a paper exam on your computer, choose to enter it from the original: upload photos, scans or a PDF, and question numbers, questions, options, passages, word banks and illustrations are entered as printed, using the paper's own answers when it has them. When it doesn't, the AI fills in the answers. Compare with the original afterwards; unclear spots are flagged under the question and can be edited directly. This requires an image-capable model for exams in Settings → AI tasks.

The whole paper is answered on one page, with an answer sheet for jumping between questions. An exam can have a time limit and is handed in when time runs out; answers stay hidden until you hand in, and you can leave and resume later. Objective questions are scored immediately; short answers written in your own words are judged by the AI on meaning, writing is scored by the AI against rubrics, and speaking is transcribed and scored locally, with read-aloud tasks assessed for pronunciation on your computer. When grading is needed, the score appears once it is done. The report shows a score out of 100, section scores and explanations for every question, and you can compare attempts or ask the AI tutor to review your overall level, strong and weak sections, and why answers were wrong. Questions and answers can be edited at any time, and earlier scores are recalculated when an answer changes. Exams can be tagged, added to study plans and sent to other computers.

### Speaking practice

Tap Speaking practice in a vocabulary book, passage, scene clip, video, exam, study plan or the daily summary to talk with the AI tutor in English, like a voice call. The whole material is the background of the conversation, and the tutor asks questions set in its context that invite you to use its words. Pause after speaking and your reply is sent automatically; you can also interrupt the tutor. Both sides appear as subtitles, the tutor's lines with a Chinese translation, and correctly used words are highlighted. The tutor points out word choice and phrasing naturally as you talk. Afterwards, ask the tutor to summarize the conversation and add new words to a vocabulary book. Speaking practice needs the voice input model; you can also type when speaking isn't convenient.

### Study plans and review

Add vocabulary books, passages and scene clips to study plans by choosing practice types, materials and dates. Create a plan without leaving the current page. Materials without question sets can be included; their questions are generated after creation.

![Create a study plan](docs/screenshots/create-plan.png)

Choose standard practice, a one-day sprint or long-term memorization. Daily tasks and vocabulary review are scheduled automatically, with learning content and completion progress shown by day.

![Study plan](docs/screenshots/plan.png)

Phonics word practice combines reading by phonics, speaking, spelling and recall. In standard practice, an easy word passes after one correct spelling attempt. Pronunciation feedback highlights sounds to improve, and progress is saved so you can resume unfinished practice. Afterwards, the AI tutor can review the words you misspelled.

![Phonics word practice](docs/screenshots/practice.png)

Complete the day's activities in sequence, then review a daily summary of words studied and question sets answered, including mistakes, explanations and tutor feedback.

![Daily learning summary](docs/screenshots/daily-summary.png)

Learning statistics show words studied and mastered, first-attempt accuracy, study time and your learning streak. Each plan has separate results for spelling, pronunciation, reading, listening and vocabulary comprehension. Every attempt at a question set is recorded, so you can review past answers and explanations and see score trends, accuracy by question type and frequently missed words. Seven badges — habit, effort, vocabulary, reading, high score, pronunciation and conversation — level up as you learn.

![Learning statistics](docs/screenshots/statistics.png)

### AI tutor

Get explanations of words, usage and sentences based on your materials and progress. The tutor can also create vocabulary books, passages, question sets and study plans on request. Ask about a whole passage or clip directly from the reader or clip guide. Search or pin conversations, continue asking questions, or start a new conversation from one of your earlier messages. Voice input is supported.

![AI tutor creates study materials and plans](docs/screenshots/tutor-materials.png)

### Transfer between computers

Pair computers on the same network to send vocabulary books, passages, videos, scene clips, exams and study plans. Plans can include learning progress so you can continue studying on another computer.

![Send a study plan with learning progress](docs/screenshots/devices.png)

## Usage costs

**Pindu is completely free and open source**, under the [MIT license](./LICENSE). There are no software usage or membership subscription fees.

- **AI models**: choose your own provider and model, configure your own API key, and pay the provider directly for usage.
- **Speech**: a free on-device voice is available; if you choose Volcengine Doubao TTS instead, that provider charges fees under its own terms.

Your costs depend on the model, speech service and usage, as shown in the provider's pricing and billing. Pindu does not collect these fees or include AI or speech credits. Manual vocabulary management, practice and statistics work without configuring these services.

On-device read-aloud, subtitle transcription, pronunciation scoring and voice input do not require a paid online speech service. Original video audio also works without a text-to-speech service.

## Installation

Download the installer for your system from [Releases](https://github.com/abbish/pindu/releases):

| System | Installer |
|---|---|
| macOS | `.dmg` |
| Windows | `-setup.exe` |

Requires macOS 10.15 or later, or Windows 10 or later. The on-device voice, pronunciation scoring, voice input and speaking practice need macOS 13.4 or later (macOS 14 or later on Apple silicon Macs); Windows is not affected.

Your system may ask for confirmation the first time you open the app; see the [installation guide](./INSTALL.md#1-下载安装包) (Chinese) for the steps. You can install later versions through in-app updates.

The first time you open the app, a setup guide walks you through the following. Anything you skip can be set up later in Settings:

- **AI service**: the guide recommends DeepSeek, Kimi, Zhipu GLM and MiniMax; paste your API key to connect. In Settings → AI services you can also use OpenRouter, other providers or any OpenAI-compatible endpoint.
- **Read-aloud voice**: a free on-device voice, or Volcengine Doubao TTS.
- **Speech models**: on-device models for pronunciation scoring and voice input.

Without them, you can still manage vocabulary books by hand, practise and view statistics.

Subtitle transcription, pronunciation scoring, voice input and the on-device voice require local models, which you can manage in Settings → Local models.

## Privacy

- Your learning materials and records, including AI tutor conversations, are stored on your computer. There is no usage tracking.
- When you use AI or Doubao text-to-speech, the relevant content is sent directly to the provider you configured. The on-device voice runs on your computer and sends nothing.
- Subtitle transcription, pronunciation scoring, voice input and speech recognition in speaking practice run locally. Video audio and recordings are not sent to those providers; speaking practice sends only the recognized text to your AI provider.
- Local model downloads and update checks require a network connection. You can turn off automatic update checks in Settings.
- Transfers take place on the same local network. Materials and any learning progress you choose to include are sent only to the selected paired computer.
- Service keys (API keys) are stored on your computer without encryption and are never written to logs.

See [SECURITY.md](./SECURITY.md) for details.

## Help and feedback

For setup, service configuration, updates and backups, see the [installation and usage guide](./INSTALL.md) (Chinese). Report problems in [Issues](https://github.com/abbish/pindu/issues), including your operating system, the steps you took and what happened.

## License

[MIT](./LICENSE) © 2023-2026 abbish and RedLark contributors

See the [third-party license notices](./src-tauri/licenses/THIRD_PARTY_NOTICES.md).
