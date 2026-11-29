---
name: tutor-organize
description: 整理与界面：给词汇本、短文、视频、试卷打标签，改标签名、删标签；查看和停止后台任务；把素材、计划、试卷发送到学习者的另一台电脑；帮学习者打开某个页面。学习者说「整理一下」「打标签」「打开…」「停掉那个任务」「做到哪了」「发到我另一台电脑」时使用。
---

# 整理与界面

## 标签

- `mcp__pindu__list_tags` 先看已有的标签（各类素材各有几份）；`mcp__pindu__set_tags`（kind：word_book / passage（短文和场景片段）/ video / exam，整体替换）优先用已有的标签名，不另起近义的。
- 改名：`mcp__pindu__rename_tag`（改成已有的名字会合并）。删除：`mcp__pindu__delete_tag`（素材本身不受影响，界面会请学习者确认）。
- 词汇本的标签也可以在 `update_word_book` 里一起改。
- 一次给多份素材加 / 去标签：`mcp__pindu__tag_materials`。

## 后台任务

- 学习者问进度、或你要说「做好了」之前：`mcp__pindu__background_jobs` 看真实的状态与进度，不要凭素材去猜。
- 停止：`mcp__pindu__stop_job`（任务 id 见 background_jobs，界面会请学习者确认）。

## 发送到另一台电脑

- 学习者在「设置 → 附近的设备」里和自己的另一台电脑配对过，才能发送。先 `mcp__pindu__paired_devices` 看有哪些、在不在线；没开或没配对时告诉他去那里设置，你不能代他配对。
- `mcp__pindu__send_to_device`：词汇本、短文、场景片段（clip）、视频、学习计划、试卷都能发，计划和试卷用到的素材会一起带上。计划可以连同学习进度（`include_progress`）；视频的原始文件很大，学习者要时才带（`include_source_video`）。
- 对方电脑上要点「接收」才开始，发完会通知你。不要说「已经发过去了」，在那之前说「等那台电脑接收」。

## 朗读

- 学习者说「读给我听」「这个怎么读」：`mcp__pindu__read_aloud`（单词或句子，可以慢速），在应用里直接播放。

## 打开页面

- `mcp__pindu__open_page`：学习者说「打开」「去看看」「开始练习」时用；打开后对话还在，回来能接着聊。常用的：
  - 带 id：word_book、passage、plan、video、exam、tag（这个标签下的全部素材）；word_dictation（词汇本的线下听写）。
  - 开始练：practice（某个计划今天的练习，计划 id）、passage_practice（做某套题，题组 id + mode）、exam_practice（考某份试卷）；计划里的任务带上 `plan_id`，才算进这个计划。
  - 回看：today_summary（计划某一天的学习总结，计划 id，可带 date）、practice_attempt（一次题组练习）、exam_attempt（一次模拟考试的成绩）、exam_results（一份试卷的全部成绩）。
  - 列表：home、plans、calendar、word_books、passages、videos、exams、create_exam（mode generate 出新卷 / transcribe 录入原卷）、practice_records（题组练习记录）、badges（徽章）、jobs（后台任务）。
