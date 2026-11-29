//! 学习计划：查看、新建（与新建计划页同一条路径）、调整、暂停 / 继续 / 重新学习 / 结束 / 删除；今天的任务

use super::*;

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PlanArgs {
    pub plan_id: i64,
}

/// One practice task (same as picking materials on the New Plan page). A passage / scene clip can appear several
/// times with different practices (e.g. reading first, then vocab); "read" (read aloud, no questions) cannot be
/// combined with question practices for the same passage. A word book can be practised with vocab questions:
/// give word_book_id instead of passage_id. A practice without questions yet is fine: leave set_id out and the
/// questions are generated in the background after the plan is created (shown under「准备学习计划」).
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PlanPassage {
    /// The passage or scene clip; leave out for a word book task
    #[serde(default)]
    pub passage_id: i64,
    /// A word book's vocab practice (its vocab sets are listed by list_word_books)
    #[serde(default)]
    pub word_book_id: Option<i64>,
    /// Question set to practise (from get_passage / list_word_books); leave out to use new questions generated
    /// after the plan is created
    #[serde(default)]
    pub set_id: Option<i64>,
    /// reading (default), listening, vocab (vocabulary in context), or read (just read aloud, no questions).
    /// Must match the question set's mode when set_id is given; word books only have vocab
    #[serde(default)]
    pub mode: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CreatePlanArgs {
    /// Plan name in Chinese (kept as given: use the learner's name if they gave one)
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// Word books whose words are learned in word practice (normal ones, not drafts)
    #[serde(default)]
    pub book_ids: Vec<i64>,
    /// Passages / scene clips whose vocabulary is also learned in word practice (in this order, after the books).
    /// Words already in a word book keep their progress there; the others are added automatically
    #[serde(default)]
    pub word_passage_ids: Vec<i64>,
    /// Practice method (界面：标准 / 突击 / 长期记忆): "standard" (default: learn within the date range the learner
    /// chooses, easy words go faster, early reviews are quick recognition), "sprint" (everything in one day, no reviews
    /// afterwards — cramming before a test), "thorough" (memory curve: every word gets all steps, reviews are spelling,
    /// the last 11 days are review)
    #[serde(default)]
    pub practice_mode: Option<String>,
    /// First day (YYYY-MM-DD, default today, not in the past). Sprint plans are just this one day
    #[serde(default)]
    pub start_date: Option<String>,
    /// standard: last day of the date range (YYYY-MM-DD, within a year). The last ~20% of days are review only and
    /// the plan ends on this day. New words per day and how practices are spread are worked out from the range
    #[serde(default)]
    pub end_date: Option<String>,
    /// Instead of end_date: how many days. standard 1–365 (default 14); thorough must be 21, 30, 60 or 90 (default 30);
    /// sprint is always 1
    #[serde(default)]
    pub plan_days: Option<i64>,
    /// easy (default: order from easy to hard, arranged in the background) or book (keep the word book order)
    #[serde(default)]
    pub order: Option<String>,
    /// Practice tasks in order (reading / listening / vocab questions, or read aloud); optional
    #[serde(default)]
    pub passages: Vec<PlanPassage>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct UpdatePlanArgs {
    pub plan_id: i64,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    /// Change how many days the plan takes (same ranges as create_plan; counted from the start date). Words not
    /// practised yet and unfinished practices are spread over the days left
    #[serde(default)]
    pub plan_days: Option<i64>,
    /// Switch the practice method between "standard" and "thorough" (give plan_days for the new method too;
    /// sprint plans cannot switch)
    #[serde(default)]
    pub practice_mode: Option<String>,
    /// Add these word books to the plan
    #[serde(default)]
    pub add_book_ids: Vec<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PlanPassagesArgs {
    pub plan_id: i64,
    /// words / passages / both
    pub practice_content: String,
    /// The complete passage task list in order (finished tasks must be kept)
    #[serde(default)]
    pub passages: Vec<PlanPassage>,
    /// Only for old plans without plan days: one task every N days. Plans with plan days spread the unfinished
    /// tasks over the days left automatically
    #[serde(default)]
    pub passage_interval_days: Option<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PlanWordsMasteredArgs {
    pub plan_id: i64,
    /// Word ids (from get_plan words)
    pub word_ids: Vec<i64>,
    /// true: mark as 我已掌握; false: undo
    pub mastered: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PlanWordsArgs {
    pub plan_id: i64,
    /// Word ids (from get_plan words)
    pub word_ids: Vec<i64>,
}

/// 计划任务的输入：词汇本的任务换成它的练习载体（D69），词汇本只有词汇理解；
/// 没给题组的做题练习排成「等待出题」，建好后自动出题（D71）；mode read 是只朗读
async fn plan_inputs(
    app: &tauri::AppHandle,
    passages: &[PlanPassage],
) -> Result<Vec<crate::types::passage::PlanPassageInput>, AppError> {
    let mut out = Vec::with_capacity(passages.len());
    for p in passages {
        let mode = p.mode.as_deref().unwrap_or("reading");
        if let Some(book_id) = p.word_book_id {
            let practice = crate::handlers::get_word_book_practice(app.clone(), book_id).await?;
            let carrier = match practice.passage_id {
                Some(id) => id,
                None => crate::handlers::prepare_word_book_practice(app.clone(), book_id).await?,
            };
            out.push(crate::types::passage::PlanPassageInput {
                passage_id: carrier,
                set_id: p.set_id,
                mode: "vocab".to_string(),
                pending: p.set_id.is_none(),
            });
            continue;
        }
        let (mode, set_id, pending) = match mode {
            "read" => ("reading", None, false),
            "listening" => ("listening", p.set_id, p.set_id.is_none()),
            "vocab" => ("vocab", p.set_id, p.set_id.is_none()),
            _ => ("reading", p.set_id, p.set_id.is_none()),
        };
        out.push(crate::types::passage::PlanPassageInput {
            passage_id: p.passage_id,
            set_id,
            mode: mode.to_string(),
            pending,
        });
    }
    Ok(out)
}

/// 练习方法的界面名
fn mode_text(mode: &str) -> &str {
    match mode {
        "sprint" => "突击",
        "standard" => "标准",
        _ => "长期记忆",
    }
}

/// 计划天数（D78）：突击一天；给了结束日按开始日到结束日算；否则用 plan_days 或方法的默认
fn days_of(
    mode: Option<&str>,
    start: Option<&str>,
    end: Option<&str>,
    plan_days: Option<i64>,
) -> Result<i64, AppError> {
    if mode == Some("sprint") {
        return Ok(1);
    }
    if let Some(end) = end.filter(|e| !e.trim().is_empty()) {
        let start = crate::services::plan_materials::start_date_of(start)?;
        let (Some(s), Some(e)) = (
            crate::time::parse_date(&start),
            crate::time::parse_date(end.trim()),
        ) else {
            return Err(AppError::ValidationError("结束日期格式不正确".to_string()));
        };
        if e < s {
            return Err(AppError::ValidationError(
                "结束日期不能早于开始日期".to_string(),
            ));
        }
        return Ok((e - s).num_days() + 1);
    }
    Ok(plan_days.unwrap_or_else(|| default_days(mode)))
}

/// 没给计划天数时按练习方法的默认（与新建计划页一致）
fn default_days(mode: Option<&str>) -> i64 {
    match mode {
        Some("sprint") => 1,
        Some("thorough") => 30,
        _ => 14,
    }
}

fn status_text(status: &str) -> &str {
    match status {
        "Pending" => "待开始",
        "Active" => "进行中",
        "Paused" => "已暂停",
        "Completed" => "已完成",
        "Terminated" => "已结束",
        "Draft" => "草稿",
        other => other,
    }
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PlanPassageReadArgs {
    pub plan_id: i64,
    pub passage_id: i64,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct MonthArgs {
    pub year: i32,
    /// 1–12
    pub month: i32,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct StatsArgs {
    /// How many recent days (default 14, at most 90)
    #[serde(default)]
    pub days: Option<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PreviewPlanArgs {
    #[serde(default)]
    pub book_ids: Vec<i64>,
    /// Passages / scene clips whose vocabulary is also learned (same as create_plan)
    #[serde(default)]
    pub word_passage_ids: Vec<i64>,
    /// Same as create_plan
    #[serde(default)]
    pub plan_days: Option<i64>,
    /// Same as create_plan
    #[serde(default)]
    pub practice_mode: Option<String>,
    /// Same as create_plan
    #[serde(default)]
    pub start_date: Option<String>,
    /// Same as create_plan
    #[serde(default)]
    pub end_date: Option<String>,
    /// How many practice tasks (passages field of create_plan) — to tell how they are spread
    #[serde(default)]
    pub tasks: usize,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CandidatesArgs {
    #[serde(default)]
    pub book_ids: Vec<i64>,
    #[serde(default)]
    pub plan_id: Option<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SessionArgs {
    /// From unfinished_practice
    pub session_id: String,
}

/// 改了一部分后失败：如实说明哪些已经改好了
fn partly_failed(
    done_changes: &[&str],
    what: &str,
    e: AppError,
) -> Result<CallToolResult, ErrorData> {
    if done_changes.is_empty() {
        return failed(what, e);
    }
    let message = format!(
        "{}（{} 已经改好了）",
        e.user_message(),
        done_changes.join("、")
    );
    failed(what, AppError::ValidationError(message))
}

/// 这些词汇本里还在进行的加词分析任务（id）
fn analyzing_books(app: &tauri::AppHandle, book_ids: &[i64]) -> Vec<String> {
    use tauri::Manager;
    app.state::<crate::jobs::Jobs>()
        .list()
        .into_iter()
        .filter(|job| job.kind == "word_analysis" && job.status.is_active())
        .filter(|job| {
            job.link
                .as_ref()
                .and_then(|link| link.params.get("id"))
                .and_then(serde_json::Value::as_i64)
                .is_some_and(|id| book_ids.contains(&id))
        })
        .map(|job| job.id)
        .collect()
}

#[tool_router(router = plans_router, vis = "pub(super)")]
impl PinduTools {
    #[tool(
        description = "List study plans (id, name, status, progress, words, practice method, plan days, new words per day, end date). Ended plans included.",
        annotations(read_only_hint = true)
    )]
    async fn list_plans(&self) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::get_study_plans(self.app.clone()).await {
            Ok(plans) => {
                let data: Vec<Value> = plans
                    .iter()
                    .map(|p| {
                        json!({ "id": p.id, "name": p.name, "status": status_text(&p.unified_status),
                                "progress": format!("{:.0}%", p.progress_percentage), "words": p.total_words,
                                "dailyNewWords": p.daily_new_words, "content": p.practice_content,
                                "method": mode_text(&p.practice_mode), "planDays": p.study_period_days, "end": p.end_date })
                    })
                    .collect();
                done(
                    json!(data),
                    format!("看了学习计划：共 {} 个", plans.len()),
                    None,
                )
            }
            Err(e) => failed("没能查看学习计划", e),
        }
    }

    #[tool(
        description = "One study plan in detail: status, progress, practice method and plan days, the next days' schedule (new / review words), its words (mastered / skipped with 我已掌握), practice tasks (waitingForQuestions = questions still being generated) and mock exams.",
        annotations(read_only_hint = true)
    )]
    async fn get_plan(
        &self,
        Parameters(args): Parameters<PlanArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let plan = match crate::handlers::get_study_plan(self.app.clone(), args.plan_id).await {
            Ok(p) => p,
            Err(e) => return failed("没能打开学习计划", e),
        };
        let today = crate::time::format_date(crate::time::local_today());
        // 查不到时如实说没能查看，不当成「没有」
        let schedules =
            match crate::handlers::get_study_plan_schedules(self.app.clone(), args.plan_id).await {
                Ok(s) => s,
                Err(e) => return failed("没能查看计划的日程", e),
            };
        let upcoming: Vec<Value> = schedules
            .iter()
            .filter(|s| s.schedule_date >= today || !s.completed)
            .take(7)
            .map(|s| {
                json!({ "date": s.schedule_date, "day": s.day, "newWords": s.new_words_count,
                        "reviewWords": s.review_words_count, "done": s.completed })
            })
            .collect();
        let words =
            match crate::handlers::get_study_plan_words(self.app.clone(), args.plan_id).await {
                Ok(w) => w,
                Err(e) => return failed("没能查看计划的单词", e),
            };
        let word_list: Vec<Value> = words
            .iter()
            .take(200)
            .map(|w| json!({ "id": w.id, "word": w.word, "meaning": w.meaning, "date": w.scheduled_date, "mastered": w.memory_box >= 4, "skipped": w.known }))
            .collect();
        let passages =
            match crate::handlers::get_plan_passages(self.app.clone(), args.plan_id).await {
                Ok(p) => p,
                Err(e) => return failed("没能查看计划的短文", e),
            };
        let passage_list: Vec<Value> = passages
            .iter()
            .map(|p| json!({ "passageId": p.passage_id, "title": p.title, "setId": p.set_id, "mode": p.mode, "date": p.scheduled_date, "done": p.completed_at.is_some(), "waitingForQuestions": p.awaiting_set }))
            .collect();
        let exams = match crate::handlers::get_plan_exams(self.app.clone(), args.plan_id).await {
            Ok(e) => e,
            Err(e) => return failed("没能查看计划里的模拟考试", e),
        };
        let exam_list: Vec<Value> = exams.iter().map(exam_task_json).collect();
        done(
            json!({ "id": plan.id, "name": plan.name, "description": plan.description,
                    "status": status_text(&plan.unified_status), "progress": format!("{:.0}%", plan.progress_percentage),
                    "dailyNewWords": plan.daily_new_words, "content": plan.practice_content,
                    "method": mode_text(&plan.practice_mode), "planDays": plan.study_period_days, "start": plan.start_date, "end": plan.end_date,
                    "skippedWords": words.iter().filter(|w| w.known).count(),
                    "upcoming": upcoming, "words": word_list, "totalWords": words.len(), "passages": passage_list, "exams": exam_list }),
            format!("看了学习计划《{}》", plan.name),
            None,
        )
    }

    #[tool(
        description = "What to study today: each plan's words for today (new / review, done or not, overdue days), passage tasks due, and mock exams scheduled for today or overdue (open them with open_page exam_practice + plan_id; the plan's Start button does not include exams).",
        annotations(read_only_hint = true)
    )]
    async fn today(&self) -> Result<CallToolResult, ErrorData> {
        let words = crate::handlers::get_today_study_schedules(self.app.clone()).await;
        let passages = crate::handlers::get_today_passage_tasks(self.app.clone()).await;
        let exams = crate::handlers::get_today_exam_tasks(self.app.clone()).await;
        match (words, passages, exams) {
            (Ok(words), Ok(passages), Ok(exams)) => {
                let word_tasks: Vec<Value> = words
                    .iter()
                    .map(|s| json!({ "planId": s.plan_id, "plan": s.plan_name, "newWords": s.new_words_count,
                                     "reviewWords": s.review_words_count, "status": s.status, "overdueDays": s.overdue_count }))
                    .collect();
                let passage_tasks: Vec<Value> = passages
                    .iter()
                    .map(|t| json!({ "planId": t.plan_id, "plan": t.plan_name, "passageId": t.passage_id, "title": t.title,
                                     "mode": t.mode, "setId": t.set_id, "status": t.status }))
                    .collect();
                let exam_tasks: Vec<Value> = exams.iter().map(exam_task_json).collect();
                let mut step = format!(
                    "看了今天的任务：{} 个计划要学单词，{} 篇短文",
                    words.len(),
                    passages.len()
                );
                if !exams.is_empty() {
                    step.push_str(&format!("，{} 场模拟考试", exams.len()));
                }
                done(
                    json!({ "words": word_tasks, "passages": passage_tasks, "exams": exam_tasks }),
                    step,
                    None,
                )
            }
            (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => failed("没能查看今天的任务", e),
        }
    }

    #[tool(
        description = "Create a study plan, same as the New Plan page: decide what to practise and which materials, then the practice method and how many days. Word practice (单词拼读) learns the words of word books (book_ids) and/or the vocabulary of passages and scene clips (word_passage_ids); reading / listening / vocab practices and read-aloud go in `passages` (materials without questions get them generated after creation). New words per day and how practices are spread come from plan_days. The words are arranged from easy to hard in the background (order \"book\" keeps the book order); the plan can be used right away.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn create_plan(
        &self,
        Parameters(args): Parameters<CreatePlanArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let name = args.name.trim().to_string();
        let description = args.description.clone().unwrap_or_default();
        let passages = match plan_inputs(&self.app, &args.passages).await {
            Ok(p) => p,
            Err(e) => return failed("没能新建计划", e),
        };
        let with_words = !args.book_ids.is_empty() || !args.word_passage_ids.is_empty();
        if !with_words && passages.is_empty() {
            return failed(
                "没能新建计划",
                AppError::ValidationError("至少要有单词拼读的素材或一项短文练习".to_string()),
            );
        }
        // 词要等后台分析完才进词汇本：还在分析的词汇本现在建计划会漏掉这些词
        let analyzing = analyzing_books(&self.app, &args.book_ids);
        if !analyzing.is_empty() {
            return failed(
                "还不能新建计划",
                AppError::ValidationError(format!(
                    "词汇本里的词还在后台分析（任务 {}），分析完才会进词汇本；收到完成通知后再建计划",
                    analyzing.join("、")
                )),
            );
        }
        // 与新建计划页同一条路径（D69）：单词拼读的词来自词汇本与短文 / 片段的词汇
        let request = crate::services::plan_materials::CreatePlanFromMaterialsRequest {
            name: name.clone(),
            description,
            word_sources: crate::services::plan_materials::PlanWordSources {
                book_ids: args.book_ids.clone(),
                passage_ids: args.word_passage_ids.clone(),
            },
            daily_new_words: 0,
            passages,
            passage_interval_days: None,
            practice_mode: Some(
                args.practice_mode
                    .clone()
                    .unwrap_or_else(|| "standard".to_string()),
            ),
            sprint_days: None,
            // 「练习方法 + 日期范围」（D72 / D78）：每天新词数与练习怎么分都由天数算出
            plan_days: Some(
                match days_of(
                    args.practice_mode.as_deref(),
                    args.start_date.as_deref(),
                    args.end_date.as_deref(),
                    args.plan_days,
                ) {
                    Ok(d) => d,
                    Err(e) => return failed("没能新建计划", e),
                },
            ),
            start_date: args.start_date.clone(),
        };
        let plan_id =
            // AI 老师已经按对话起好了名字和说明：不再在后台另起一个（会把学习者定的名字换掉）
            match crate::handlers::create_plan_from_materials_with(self.app.clone(), request, false)
                .await
            {
                Ok(id) => id,
                Err(e) => return failed("没能新建计划", e),
            };
        let mut job = None;
        if with_words && args.order.as_deref() != Some("book") {
            match crate::handlers::start_study_plan_ordering(self.app.clone(), plan_id).await {
                Ok(id) => {
                    crate::mcp::job_notice::track(&id, false);
                    job = Some(id);
                }
                Err(e) => self.logger().warn(
                    "TUTOR",
                    "没能开始安排学习顺序，计划按词汇本顺序",
                    Some(&e.to_string()),
                ),
            }
        }
        done(
            json!({ "planId": plan_id, "orderingInBackground": job.is_some(),
                    "note": job.is_some().then_some("The plan exists and can be used now; its words are being arranged from easy to hard in the background.") }),
            format!("新建了学习计划《{}》", name),
            Some(json!({ "kind": "plan", "id": plan_id, "title": name, "jobId": job })),
        )
    }

    #[tool(
        description = "Change a study plan: name / description, how many days it takes (respreads words not practised yet and unfinished practices), switch the practice method standard ↔ thorough, or add word books. Only the fields you give are changed.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn update_plan(
        &self,
        Parameters(args): Parameters<UpdatePlanArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let plan = match crate::handlers::get_study_plan(self.app.clone(), args.plan_id).await {
            Ok(p) => p,
            Err(e) => return failed("没能打开学习计划", e),
        };
        let mut changes = Vec::new();
        if args.name.is_some() || args.description.is_some() {
            let name = args
                .name
                .clone()
                .map(|n| n.trim().to_string())
                .unwrap_or(plan.name.clone());
            let description = args.description.clone().or(Some(plan.description.clone()));
            if let Err(e) = crate::handlers::update_study_plan_basic_info(
                self.app.clone(),
                args.plan_id,
                name,
                description,
            )
            .await
            {
                return failed("没能修改计划", e);
            }
            changes.push("名称和说明");
        }
        if args.plan_days.is_some() || args.practice_mode.is_some() {
            let days = args
                .plan_days
                .or(plan.study_period_days.filter(|d| *d > 0).map(i64::from))
                .unwrap_or_else(|| default_days(args.practice_mode.as_deref()));
            if let Err(e) = crate::handlers::set_plan_period(
                self.app.clone(),
                args.plan_id,
                days,
                args.practice_mode.clone(),
            )
            .await
            {
                return partly_failed(&changes, "没能改计划天数", e);
            }
            changes.push(if args.practice_mode.is_some() {
                "练习方法与天数"
            } else {
                "计划天数"
            });
        }
        if !args.add_book_ids.is_empty() {
            let analyzing = analyzing_books(&self.app, &args.add_book_ids);
            if !analyzing.is_empty() {
                return partly_failed(
                    &changes,
                    "还不能追加词汇本",
                    AppError::ValidationError(format!(
                        "词汇本里的词还在后台分析（任务 {}），分析完才会进词汇本；收到完成通知后再追加",
                        analyzing.join("、")
                    )),
                );
            }
            if let Err(e) = crate::handlers::add_word_books_to_plan(
                self.app.clone(),
                args.plan_id,
                args.add_book_ids.clone(),
            )
            .await
            {
                return partly_failed(&changes, "没能追加词汇本", e);
            }
            changes.push("追加了词汇本");
        }
        done(
            json!({ "changed": changes }),
            format!("改好了计划《{}》：{}", plan.name, changes.join("、")),
            Some(json!({ "kind": "plan", "id": args.plan_id, "title": plan.name })),
        )
    }

    #[tool(
        description = "Set what a plan practises (words / passages / both) and its practice tasks in order (same task format as create_plan; tasks without questions get them generated). Unfinished tasks are spread over the plan's days left; finished tasks are kept.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn set_plan_passages(
        &self,
        Parameters(args): Parameters<PlanPassagesArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let request = crate::types::passage::SetPlanPassagesRequest {
            plan_id: args.plan_id,
            practice_content: args.practice_content.clone(),
            passages: match plan_inputs(&self.app, &args.passages).await {
                Ok(p) => p,
                Err(e) => return failed("没能调整计划的短文", e),
            },
            interval_days: args.passage_interval_days,
        };
        match crate::handlers::set_plan_passages(self.app.clone(), request).await {
            Ok(()) => done(
                json!({ "updated": true }),
                format!("排好了计划里的 {} 篇短文", args.passages.len()),
                None,
            ),
            Err(e) => failed("没能修改计划里的短文", e),
        }
    }

    #[tool(
        description = "Pause a study plan (no practice or reviews while paused; resuming shifts the schedule).",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn pause_plan(
        &self,
        Parameters(args): Parameters<PlanArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::pause_study_plan(self.app.clone(), args.plan_id).await {
            Ok(()) => done(
                json!({ "paused": true }),
                "暂停了学习计划".to_string(),
                None,
            ),
            Err(e) => failed("没能暂停计划", e),
        }
    }

    #[tool(
        description = "Resume a paused study plan (unfinished days move later by the paused days).",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn resume_plan(
        &self,
        Parameters(args): Parameters<PlanArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::resume_study_plan(self.app.clone(), args.plan_id).await {
            Ok(()) => done(
                json!({ "resumed": true }),
                "继续了学习计划".to_string(),
                None,
            ),
            Err(e) => failed("没能继续计划", e),
        }
    }

    #[tool(
        description = "Learn an ended or finished plan again from today (the schedule moves to today; records are kept).",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn restart_plan(
        &self,
        Parameters(args): Parameters<PlanArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::restart_study_plan(self.app.clone(), args.plan_id).await {
            Ok(()) => done(
                json!({ "restarted": true }),
                "重新开始了学习计划".to_string(),
                None,
            ),
            Err(e) => failed("没能重新开始计划", e),
        }
    }

    #[tool(
        description = "End a study plan early (records are kept; it can be learned again later). The learner is asked to confirm.",
        annotations(read_only_hint = false, destructive_hint = true)
    )]
    async fn end_plan(
        &self,
        Parameters(args): Parameters<PlanArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::terminate_study_plan(self.app.clone(), args.plan_id).await {
            Ok(()) => done(json!({ "ended": true }), "结束了学习计划".to_string(), None),
            Err(e) => failed("没能结束计划", e),
        }
    }

    #[tool(
        description = "Deletes a study plan with its schedule and practice records (cannot be undone). The learner is asked to confirm.",
        annotations(read_only_hint = false, destructive_hint = true)
    )]
    async fn delete_plan(
        &self,
        Parameters(args): Parameters<PlanArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::delete_study_plan(self.app.clone(), args.plan_id).await {
            Ok(()) => done(
                json!({ "deleted": true }),
                "删除了学习计划".to_string(),
                None,
            ),
            Err(e) => failed("没能删除计划", e),
        }
    }

    #[tool(
        description = "Remove words from a study plan (the words stay in their word book). The learner is asked to confirm.",
        annotations(read_only_hint = false, destructive_hint = true)
    )]
    async fn remove_words_from_plan(
        &self,
        Parameters(args): Parameters<PlanWordsArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::batch_remove_words_from_plan(
            self.app.clone(),
            args.plan_id,
            args.word_ids.clone(),
        )
        .await
        {
            Ok(()) => done(
                json!({ "removed": args.word_ids.len() }),
                format!("从计划里移除了 {} 个词", args.word_ids.len()),
                None,
            ),
            Err(e) => failed("没能从计划里移除这些词", e),
        }
    }

    #[tool(
        description = "Mark words of a plan as 我已掌握 (skipped: counted as mastered, no more practice or reviews), or undo it (mastered = false: they are scheduled again). Use when the learner says they already know some words.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn set_words_mastered(
        &self,
        Parameters(args): Parameters<PlanWordsMasteredArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::set_plan_words_known(
            self.app.clone(),
            args.plan_id,
            args.word_ids.clone(),
            args.mastered,
            None,
        )
        .await
        {
            Ok(_) => done(
                json!({ "words": args.word_ids.len(), "mastered": args.mastered }),
                if args.mastered {
                    format!("把 {} 个词标成了「我已掌握」", args.word_ids.len())
                } else {
                    format!(
                        "取消了 {} 个词的「我已掌握」，会重新安排练习",
                        args.word_ids.len()
                    )
                },
                None,
            ),
            Err(e) => failed("没能修改这些词", e),
        }
    }

    #[tool(
        description = "Learning statistics and achievements: how many English words the learner knows (known: practised in spelling or answered right in vocabulary questions; mastered: can spell) and the next milestone, words read, total study time and days, streak, the weekly goal (3 days of 10+ minutes) this week, this week vs last week, recent improvements, the levelled badges (level 0-5 each, what the next level needs and how much is left), the note shown on the home page (「AI 老师的观察」); plus accuracy, words practised / mastered per day over the last N days (default 14) and the words got wrong most in that period. Use it to praise progress with real numbers.",
        annotations(read_only_hint = true)
    )]
    async fn study_stats(
        &self,
        Parameters(args): Parameters<StatsArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let days_back = args.days.unwrap_or(14).clamp(1, 90);
        let trouble = match crate::repositories::tutor_repository::trouble_words(
            &self.pool(),
            &crate::time::days_ago_utc(days_back),
            20,
        )
        .await
        {
            Ok(t) => t,
            Err(e) => return failed("没能查看学习统计", e),
        };
        let trouble: Vec<Value> = trouble
            .iter()
            .map(|t| json!({ "word": t.word, "meaning": t.meaning, "book": t.book_title, "wrong": t.wrong, "answers": t.attempts }))
            .collect();
        let stats = crate::handlers::get_study_statistics(self.app.clone()).await;
        let days = crate::handlers::get_daily_learning_activity(self.app.clone(), days_back).await;
        let growth = crate::handlers::get_learning_growth(self.app.clone()).await;
        let badges = crate::handlers::get_badges(self.app.clone()).await;
        // 首页「AI 老师的观察」现在显示的那段话（学习者可能就是看了它来问的）；读不到不影响统计
        let home_note = crate::handlers::get_growth_note(self.app.clone())
            .await
            .ok()
            .and_then(|s| s.note)
            .map(|n| json!({ "text": n.text, "at": n.generated_at }))
            .unwrap_or(Value::Null);
        match (stats, days, growth, badges) {
            (Ok(stats), Ok(days), Ok(g), Ok(b)) => done(
                {
                    let mut v = growth_json(&g, &b);
                    v["totalWordsLearned"] = json!(stats.total_words_learned);
                    v["averageAccuracy"] = json!(stats.average_accuracy);
                    v["daily"] = serde_json::to_value(&days).unwrap_or(Value::Null);
                    v["troubleWords"] = json!(trouble);
                    v["homeNote"] = home_note;
                    v
                },
                "看了学习统计".to_string(),
                None,
            ),
            (Err(e), _, _, _) | (_, Err(e), _, _) | (_, _, Err(e), _) | (_, _, _, Err(e)) => {
                failed("没能查看学习统计", e)
            }
        }
    }

    #[tool(
        description = "Mark a read-only passage task of a plan as read (tasks without a question set).",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn mark_passage_read(
        &self,
        Parameters(args): Parameters<PlanPassageReadArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::complete_plan_passage_reading(
            self.app.clone(),
            args.plan_id,
            args.passage_id,
            // AI 老师代为标记：不知道读了多久，不记时长
            None,
        )
        .await
        {
            Ok(()) => done(
                json!({ "done": true }),
                "记下了这篇短文已读完".to_string(),
                None,
            ),
            Err(e) => failed("没能标记读完", e),
        }
    }

    #[tool(
        description = "Practice history of a plan: each session's date, time spent, words passed, and the words not passed (mistakes). Also lists unfinished sessions that can be continued.",
        annotations(read_only_hint = true)
    )]
    async fn practice_history(
        &self,
        Parameters(args): Parameters<PlanArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let sessions =
            match crate::handlers::get_plan_practice_sessions(self.app.clone(), args.plan_id).await
            {
                Ok(s) => s,
                Err(e) => return failed("没能查看练习记录", e),
            };
        let data: Vec<Value> = sessions
            .iter()
            .take(30)
            .map(|s| {
                let missed: Vec<String> = s
                    .word_states
                    .iter()
                    .filter(|w| w.completed && !w.passed)
                    .map(|w| w.word_info.word.clone())
                    .collect();
                json!({ "date": s.schedule_date, "completed": s.completed, "minutes": s.active_time / 60000,
                        "words": s.word_states.len(), "passed": s.word_states.iter().filter(|w| w.passed).count(),
                        "missed": missed })
            })
            .collect();
        done(
            json!(data),
            format!("看了练习记录：{} 次", sessions.len()),
            None,
        )
    }

    #[tool(
        description = "Memory levels of a plan's words: not started / learning / mastered, how many reviews are due today and the next review date.",
        annotations(read_only_hint = true)
    )]
    async fn plan_memory(
        &self,
        Parameters(args): Parameters<PlanArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::get_plan_memory_overview(self.app.clone(), args.plan_id).await {
            Ok(m) => done(
                serde_json::to_value(&m).unwrap_or(Value::Null),
                "看了单词的记忆情况".to_string(),
                None,
            ),
            Err(e) => failed("没能查看记忆情况", e),
        }
    }

    #[tool(
        description = "Statistics of one plan: time spent, study days, accuracy, words that are often wrong, parts of speech.",
        annotations(read_only_hint = true)
    )]
    async fn plan_stats(
        &self,
        Parameters(args): Parameters<PlanArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::get_study_plan_statistics(self.app.clone(), args.plan_id).await {
            Ok(s) => done(
                serde_json::to_value(&s).unwrap_or(Value::Null),
                "看了这个计划的统计".to_string(),
                None,
            ),
            Err(e) => failed("没能查看计划统计", e),
        }
    }

    #[tool(
        description = "Study calendar of a month: which days had study tasks and whether they were done, plus monthly totals.",
        annotations(read_only_hint = true)
    )]
    async fn calendar_month(
        &self,
        Parameters(args): Parameters<MonthArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::get_calendar_month_data(
            self.app.clone(),
            args.year,
            args.month,
            Some(false),
        )
        .await
        {
            Ok(m) => done(
                serde_json::to_value(&m).unwrap_or(Value::Null),
                format!("看了 {} 年 {} 月的学习日历", args.year, args.month),
                None,
            ),
            Err(e) => failed("没能查看学习日历", e),
        }
    }

    #[tool(
        description = "Preview a plan before creating it with the same practice method and plan days: how many words (from word books and/or passages' vocabulary, counted once each), about how many new words per day, when it ends, and how the practice tasks would be spread.",
        annotations(read_only_hint = true)
    )]
    async fn preview_plan(
        &self,
        Parameters(args): Parameters<PreviewPlanArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let request = crate::services::plan_materials::PlanMaterialsPreviewRequest {
            sources: crate::services::plan_materials::PlanWordSources {
                book_ids: args.book_ids.clone(),
                passage_ids: args.word_passage_ids.clone(),
            },
            daily_new_words: 0,
            sprint_days: None,
            start_date: args.start_date.clone(),
            plan_days: Some(
                match days_of(
                    args.practice_mode.as_deref(),
                    args.start_date.as_deref(),
                    args.end_date.as_deref(),
                    args.plan_days,
                ) {
                    Ok(d) => d,
                    Err(e) => return failed("没能预览计划", e),
                },
            ),
            practice_mode: Some(
                args.practice_mode
                    .clone()
                    .unwrap_or_else(|| "standard".to_string()),
            ),
        };
        let days = request.plan_days.unwrap_or(14);
        let (interval, per_day) = crate::services::plan_passages::spread(args.tasks, days);
        let tasks_text = (args.tasks > 0).then(|| {
            if per_day > 1 {
                format!("每天 {per_day} 项")
            } else if interval == 1 {
                "每天一项".to_string()
            } else {
                format!("每 {interval} 天一项")
            }
        });
        match crate::handlers::preview_plan_materials(self.app.clone(), request).await {
            Ok(r) => {
                let m = &r.plan_metadata;
                done(
                    json!({ "words": m.total_words, "days": m.study_period_days, "start": m.start_date, "end": m.end_date,
                            "newWordDays": r.daily_plans.iter().filter(|d| !d.words.is_empty()).count(),
                            "newWordsPerDay": r.daily_plans.first().map(|d| d.words.len()),
                            "practices": tasks_text }),
                    format!(
                        "预览了计划：{} 个词，共 {} 天",
                        m.total_words, m.study_period_days
                    ),
                    None,
                )
            }
            Err(e) => failed("没能预览计划", e),
        }
    }

    #[tool(
        description = "Arrange a plan's words again from easy to hard (only words not practised yet; runs in the background).",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn reorder_plan(
        &self,
        Parameters(args): Parameters<PlanArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::start_study_plan_ordering(self.app.clone(), args.plan_id).await {
            Ok(job) => {
                crate::mcp::job_notice::track(&job, true);
                done(
                    json!({ "started": true, "jobId": job, "note": "Not done yet: the new order applies when the job finishes; you will get a notice." }),
                    "开始按从易到难重新排学习顺序（后台进行）".to_string(),
                    None,
                )
            }
            Err(e) => failed("没能重新排学习顺序", e),
        }
    }

    #[tool(
        description = "Passages that fit a plan (or some word books), ranked by how many of their words they use, with their question sets — to pick passages for create_plan / set_plan_passages.",
        annotations(read_only_hint = true)
    )]
    async fn plan_passage_candidates(
        &self,
        Parameters(args): Parameters<CandidatesArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let request = crate::types::passage::PlanPassageCandidatesRequest {
            book_ids: args.book_ids.clone(),
            plan_id: args.plan_id,
        };
        match crate::handlers::get_plan_passage_candidates(self.app.clone(), request).await {
            Ok(list) => {
                let data: Vec<Value> = list
                    .iter()
                    .take(30)
                    .map(|c| json!({ "passageId": c.passage.id, "title": c.passage.title, "level": c.passage.level,
                                     "sharedWords": c.overlap,
                                     "sets": c.sets.iter().map(|s| json!({ "id": s.id, "name": s.name, "mode": s.mode })).collect::<Vec<_>>() }))
                    .collect();
                done(
                    json!(data),
                    format!("找了适合的短文：{} 篇", list.len()),
                    None,
                )
            }
            Err(e) => failed("没能找适合的短文", e),
        }
    }

    #[tool(
        description = "Unfinished word practice sessions (left in the middle) that can be continued or discarded.",
        annotations(read_only_hint = true)
    )]
    async fn unfinished_practice(&self) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::get_incomplete_practice_sessions(self.app.clone()).await {
            Ok(list) => {
                let data: Vec<Value> = list
                    .iter()
                    .map(|s| json!({ "sessionId": s.session_id, "planId": s.plan_id, "scheduleId": s.schedule_id, "plan": s.plan_title,
                                     "date": s.schedule_date, "words": s.word_states.len(),
                                     "done": s.word_states.iter().filter(|w| w.completed).count() }))
                    .collect();
                done(
                    json!(data),
                    format!("看了没练完的练习：{} 次", list.len()),
                    None,
                )
            }
            Err(e) => failed("没能查看没练完的练习", e),
        }
    }

    #[tool(
        description = "Discard an unfinished practice session (its answers so far are dropped). The learner is asked to confirm.",
        annotations(read_only_hint = false, destructive_hint = true)
    )]
    async fn discard_practice(
        &self,
        Parameters(args): Parameters<SessionArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::cancel_practice_session(self.app.clone(), args.session_id.clone())
            .await
        {
            Ok(()) => done(
                json!({ "discarded": true }),
                "放弃了这次没练完的练习".to_string(),
                None,
            ),
            Err(e) => failed("没能放弃这次练习", e),
        }
    }
}

/// 计划里的一场模拟考试（今天的任务、计划详情）
fn exam_task_json(t: &crate::types::exam::PlanExamTask) -> Value {
    json!({ "planId": t.plan_id, "plan": t.plan_name, "examId": t.exam_id, "title": t.title, "date": t.scheduled_date,
            "status": t.status, "examReady": t.exam_status == "ready", "attemptId": t.attempt_id })
}

/// 学习统计里的词汇量与成就（D87 / D88）：给 AI 老师用真实数字夸进步
fn growth_json(g: &crate::types::LearningGrowth, b: &crate::types::BadgeOverview) -> Value {
    let week = |w: &crate::types::GrowthWeek| json!({ "known": w.known_new, "wordsRead": w.words_read_new, "minutes": w.active_ms_new / 60000, "passages": w.passages_new });
    let badges: Vec<Value> = b.badges.iter().map(badge_json).collect();
    json!({
        "known": g.known,
        "mastered": g.mastered,
        "seenOnly": g.seen_only,
        "knownThisWeek": g.known_this_week,
        "knownLastWeek": g.known_last_week,
        "nextMilestone": g.milestones.iter().find(|m| m.reached_date.is_none()).map(|m| m.count),
        "wordsRead": g.words_read,
        "passagesRead": g.passages_read,
        "studyMinutes": g.total_active_ms / 60000,
        "studyDays": g.study_days,
        "firstStudyDate": g.first_study_date,
        "streakDays": g.streak_days,
        "thisWeek": g.weeks.last().map(week),
        "lastWeek": g.weeks.iter().rev().nth(1).map(week),
        "improvements": serde_json::to_value(&g.highlights).unwrap_or(Value::Null),
        "weekGoal": { "daysThisWeek": g.week_goal_dates.len(), "daysNeeded": crate::services::growth::GOAL_DAYS_PER_WEEK, "weeksReached": g.goal_weeks },
        "badges": { "list": badges, "levelsEarned": b.earned, "levelsTotal": b.total },
    })
}

/// 一枚徽章：现在几级、下一级要多少（学习时长换成分钟）
fn badge_json(x: &crate::types::Badge) -> Value {
    let (scale, unit) = if x.id == "time" {
        (60_000, "分钟")
    } else {
        (1, x.unit.as_str())
    };
    let next = x.targets.get(x.level as usize).copied();
    json!({
        "name": x.name,
        "how": x.description,
        "level": x.level,
        "maxLevel": x.targets.len(),
        "current": x.current / scale,
        "nextLevelAt": next.map(|t| t / scale),
        "leftToNext": next.map(|t| ((t - x.current).max(0) + scale - 1) / scale),
        "unit": unit,
        "lastLevelDate": x.level_dates.iter().rev().flatten().next(),
    })
}
