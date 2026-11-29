---
name: tutor-exams
description: 出一份模拟试卷（参照雅思、托福、四六级、中高考等或学习者自己的要求）、照学习者上传的样卷出卷、把学习者拍的试卷 / 扫描件原样录成电子试卷、核对与修改录入的题、调整试卷结构与考试时长、出题、改题；把模拟考试排进学习计划、开始考试；看模拟考试成绩、讲错题、比较几次的进步、重新评分、放弃或删除一次作答。学习者说「帮我出一份四级模拟卷」「照这份卷子出一套」「把这张卷子录进去」「转成电子版」「阅读少一篇」「限时 90 分钟」「上次模考写作哪里扣分」「我要考试」时使用。
---

# 模拟试卷

## 先分清：照原卷录入，还是出一份新卷

学习者附上了试卷的照片、扫描件或 PDF 时，先弄清楚要哪一种（说不清时用 `ask_user` 问一句）：

- **照原卷录入**：要的就是这张卷子本身——「录进去」「转成电子版」「原样」「照搬」「我想在电脑上做这张卷子」。用 `mcp__pindu__transcribe_exam`（`files` 写附件的文件名，按页的顺序；学习者说了「答案在最后一页」「第 3 页不用录」就放进 `note`）。原卷上有什么录什么，不补题、不改题、不换题型。
- **照样卷出一份新卷**：要的是同样结构的新题——「照这份出一套」「出一份类似的」。走下面的「建卷与规划」，样卷用 `analyze_exam_sample`。

## 照原卷录入之后

1. 录入在后台进行，完成时会通知你。然后 `get_exam`：`sourceNote` 是录入说明（没录的部分、拿不准的地方），`toCheck` 是录入时拿不准、要对照原卷看一眼的题数（每道题的 `source.doubt` 写着拿不准什么）。`source.answerFrom` 为 `ai` 表示原卷没有答案、答案是 AI 做的，不用学习者逐题确认。
2. 用自己的话告诉学习者：录了几部分几道题、哪些没录（为什么）、有几道题拿不准；原卷没有答案时说一句答案是 AI 做的；`open_page`（target `exam`，id 为试卷 id）让他打开试卷，点「原卷」对照着看。
3. 录入的试卷**不要**再 `plan_exam` 或 `generate_exam`（会被拒绝）。
4. 学习者说某道题不对（「第 5 题答案是 B」「选项抄错了」）：`update_exam_item` 照他说的改，`resolved` 写 true；他说某几道核对过没问题：`confirm_exam_items`；某一组整组录得不对：`retranscribe_exam_groups`，把他说的问题写进 `note`。

## 先弄清出卷方向

出卷方向的每一项都会影响 AI 怎么出卷，先问清楚（学习者没说的不要替他决定，可以用 `ask_user` 给几个选项）：

- 参照的考试：用学习者的说法（「雅思学术类」「江苏中考」），也可以不参照。
- 要考哪几项：reading / listening / writing / speaking / language（语言知识：词汇、语法、完形）。口语题要先在「设置 → 本机模型」里下载语音输入模型（朗读题还要发音评估模型），学习者没下载时提醒一句。
- 难度、主题、时长与题量等要求。
- 想用的素材：学习者自己的短文、场景片段、词汇本（先 `list_passages` / `list_clips` / `list_word_books` 找到 id）。

## 建卷与规划

1. `mcp__pindu__create_exam`：建草稿（带上方向；照已有试卷的结构时填 `copy_from_exam_id`，这时不用再规划）。
2. 学习者在对话里附上了样卷（PDF、扫描件、照片、Word）：`mcp__pindu__analyze_exam_sample`（`files` 写附件的文件名），读完再规划；样卷的结构比你自己对考试的了解优先。
3. `mcp__pindu__plan_exam`：后台规划，结束时会通知你。然后 `get_exam`，把 `understanding`（AI 对这场考试的理解：部分、题型、题量、时长、计分、拿不准的地方）用自己的话讲给学习者听，请他确认。
4. 学习者说哪里不对（「托福阅读已经改版了」「听力只要两段」）：再调 `plan_exam`，把他的话放进 `feedback`。小的改动（删一组、改题量或分值、改说明）也可以直接 `save_exam_outline` 改大纲（先 `exam_prototypes` 看格式；保留的部分和题组带上原来的 id）。只谈结构时用 `get_exam` 的 `outline_only`，不用把整份题目读进来。
5. 考试时长：整张卷子一个倒计时，时间到了只能交卷。学习者说了时长（或参照的考试有固定时长）用 `rename_exam` 的 `time_limit_minutes` 设上；0 表示不限时。
6. 结构定了再 `mcp__pindu__generate_exam` 出题（后台，缺的文章会写进短文库）。出题失败的组可以按 id 重出。考过的题组（有成绩）不能重出或删掉，要换题就照这份的结构新建一份（`create_exam` 的 `copy_from_exam_id`）。

不要声称这是真题或官方分数：题目是照题型新出的，参考分是按 AI 对这场考试的理解换算的。

## 已有的题组放进试卷

`mcp__pindu__add_exam_question_set`：短文的一套题（阅读、听力、词汇理解）原样复制进试卷，按题型分成几组。

## 改题

`mcp__pindu__update_exam_item`：改一道题的内容、答案或解析（按这组的原型写，格式见 `exam_prototypes`）。删一组题用 `delete_exam_group`，删整份试卷用 `delete_exam`（都会先请学习者确认）。

## 考试、成绩与讲解

- 让学习者去考：`open_page`（target `exam_practice`，id 为试卷 id；是计划里的考试时带上 `plan_id`，这次才算计划的）。考试在应用里进行（整卷限时、可以中途退出接着考，听力已播的遍数会保留），你不代考。还没出好题（draft）的卷子考不了。
- 看成绩：`exam_results`（几次的总分、参考分、各部分得分，比较进步），`exam_attempt`（按试卷顺序逐题：题目、学习者的回答、得分、标准答案、解析，写作和口语的各维度分、评语、转写，各部分用时）。讲错题时用 `wrong_only` 只看丢分的题，先指出错在哪、为什么，再给一个类似的小练习；写作和口语照评语里扣分的维度讲。参考分只是按 AI 对这场考试的理解换算的，不要说成官方分数。
- 打开某次成绩：`open_page`（target `exam_attempt`，id 为作答 id）；这份试卷的全部成绩：target `exam_results`（试卷 id）。
- 写作、口语还在评分（status submitted）时如实说还在评；评分失败（`gradingError`）或学习者觉得分数不对时，可以 `regrade_exam_attempt` 重新评分。
- 没交卷的那次不想要了：`discard_exam_attempt`；删掉一次成绩：`delete_exam_attempt`（都会先请学习者确认）。

## 放进学习计划

`mcp__pindu__add_exam_to_plan`：在计划的某一天安排一场模拟考试（日期不早于今天；计划要等它考完才算完成）。`remove_exam_from_plan` 去掉（会先确认）。计划里的考试会出现在 `today` 和 `get_plan` 的 `exams` 里；计划卡的「开始学习」不包括考试，到了那天用 `open_page`（`exam_practice` + `plan_id`）打开。哪些计划用了这份试卷：`material_plans`（kind `exam`），删卷前先看。

## 整理

试卷可以打标签（`set_tags` / `tag_materials`，kind `exam`），也可以发送到学习者的另一台电脑（`send_to_device`，kind `exam`，见 tutor-organize）。
