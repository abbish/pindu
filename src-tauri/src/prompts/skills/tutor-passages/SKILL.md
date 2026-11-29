---
name: tutor-passages
description: 写一篇练习用的短文、把一段英文存成短文、给短文出阅读理解 / 听力题；改短文的标题难度、词汇、译文；看、改名、删除题组；删除短文；看题组的练习记录与成绩、讲某一次哪里做错了。学习者说「写个小故事用上这些词」「存下来」「出几道题」「这句翻译不对」「把这篇删了」「上次那套题错在哪」「我的阅读练得怎么样」时使用。
---

# 短文与题组

## 写一篇新短文：你自己写

- 你掌握你们聊过的全部内容（学习者的水平、刚讲的语法点、想要的情节和语气、已经会的词），所以短文由你来写，结合这些上下文。
- 写之前想清楚：这篇是为哪些词或哪个语法点写的、给谁读（水平）、多长。一般 120–300 词；低年级更短、句子更简单。
- 要学的词要自然地出现，每个至少一次；不要为了塞词写出别扭的句子。
- 学习者想先看看时，先把正文发在回答里，等他满意再保存；学习者说直接存，就直接存。

## 保存：`mcp__pindu__save_passage`

- `text`：英文正文原样，一段一行；不要带中文、标题、题号。
- `vocabulary`：这篇要学的词或词组（原形）和这里的中文意思。程序会核对每个都出现在正文里（went 算 go，词组可以变形），没出现的会退回，按提示改正文或去掉这个词再存。
- `title`：学习者说了标题就原样用（中文也照抄，不要翻成英文）；没说时可以不写，程序会起。
- 学习者给的一段英文想留着学，也用它原样保存（这时 `vocabulary` 可以不填，程序挑重点词）。
- 翻译在后台做：保存后短文立即出现在对话里的卡片上，翻译好就能打开学。回答里说一句即可。

## 出题：`mcp__pindu__create_question_set`

- 先 `mcp__pindu__list_passages`（可按词汇本、AI 写的 / 导入的、标题筛选）找到短文 id；刚存的短文翻译好后才会出现在列表里，还没出现时告诉学习者稍后再来出题。
- 阅读理解用 reading，听力用 listening；题量默认 3 道选择 + 2 道判断，学习者有要求就按要求。
- 词汇理解（全英文的词义题）用 vocab；词汇本也能出词汇理解题：传 word_book_id（不传 passage_id），用词汇本的词与例句出题。
- 出题在后台进行，做好后会通知你。

## 改短文与题组

- 先 `mcp__pindu__get_passage`：句子带序号，题组带 id。
- 标题、难度（a1 / a2 / b1 / b2）、场景：`mcp__pindu__update_passage`。
- 某句译文：`mcp__pindu__update_translation`（序号从 0 开始）。
- 词汇：`mcp__pindu__set_passage_vocabulary`（add 的词要出现在正文里；remove 去掉）。
- 题组：`mcp__pindu__get_question_set` 看题目和答案（可以和学习者一起讲题）；`rename_question_set` 改名。
- 删除短文、题组：`mcp__pindu__delete_passage` / `mcp__pindu__delete_question_set`，界面会请学习者确认；没结束的计划还在用的删不了。
- 练习成绩：总体看 `mcp__pindu__passage_results`；每一次作答（短文、场景片段、词汇本的词汇理解题，计划里做的和自由练习都在）看 `mcp__pindu__practice_records`，可按素材、题组、练习方式、来源、做完没做完筛（多的用 offset 翻页），同时给出平均 / 最好 / 最近成绩、各题型正确率、词汇理解常错的词。`awaitingGrade` 的那次开放题还没评出分，成绩只算了客观题。
- 讲某一次哪里错了：`mcp__pindu__practice_attempt`（attemptId 来自 practice_records）逐题看学习者的答案和正确答案，挑错的讲清原因；想让学习者自己看那一次，用 `open_page` 的 `practice_attempt`，全部记录是 `practice_records`。
- 短文里还不在词汇本的重点词：`mcp__pindu__passage_new_words`；收进词汇本：`mcp__pindu__add_passage_words_to_book`（后台做拼读分析，之后成为这篇短文关联词汇本的词汇）。只想读的时候点得开单词卡：`mcp__pindu__prepare_word_cards`。
- 重新挑这篇的词汇：你读完正文自己挑（值得学、水平合适、和场景相关），用 `set_passage_vocabulary` 加 / 去。
- 讲句子：直接在回答里讲（结构、成分、语法点、用法），不需要工具。
