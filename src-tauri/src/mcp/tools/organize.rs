//! 界面与整理：打开页面、后台任务、标签

use super::*;
use tauri::Emitter;

/// 打开哪个页面（前端监听 `tutor-open-page` 后跳转）
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct OpenPageArgs {
    /// With id: word_book / word_dictation (offline dictation of a word book) / passage / plan / video / exam /
    /// exam_results (an exam's attempt records) / exam_practice (start or continue this exam; exam id) /
    /// exam_attempt (one exam attempt's report; attempt id) / practice (today's practice of a plan; plan id) /
    /// today_summary (a plan's day summary; plan id, date optional) / passage_practice (answer a question set; set id + mode) /
    /// practice_attempt (a finished question set attempt; attemptId from practice_records) / tag (all materials with a tag; tag id).
    /// continue_practice (session_id from unfinished_practice). dialogue_practice: a voice-call dialogue practice on a material
    /// (kind + id of the material; with dialogue_id it shows that past practice's summary instead). Without id: home / plans / calendar / word_books / passages /
    /// videos / exams / create_exam (mode generate = AI writes a new paper, transcribe = copy a paper) / practice_records / badges / jobs
    pub target: String,
    /// The id of the word book / passage / plan / video / exam / question set / attempt / tag
    #[serde(default)]
    pub id: Option<i64>,
    /// passage_practice: reading / listening / vocab (must match the question set); create_exam: generate / transcribe
    #[serde(default)]
    pub mode: Option<String>,
    /// passage_practice / exam_practice: the study plan this task belongs to (from today / get_plan), so it counts for the plan; leave out for free practice
    #[serde(default)]
    pub plan_id: Option<i64>,
    /// today_summary: the day (YYYY-MM-DD, default today)
    #[serde(default)]
    pub date: Option<String>,
    /// continue_practice: the session from unfinished_practice (empty = the latest)
    #[serde(default)]
    pub session_id: Option<String>,
    /// dialogue_practice: the material kind — word_book / passage (passage or scene clip) / video / exam / plan
    #[serde(default)]
    pub kind: Option<String>,
    /// dialogue_practice: a past practice to look back at (from dialogue_records)
    #[serde(default)]
    pub dialogue_id: Option<String>,
}

/// 目标 → 页面键与参数（navigation.ts 的路由表）
pub fn page_of(args: &OpenPageArgs) -> Option<(&'static str, Value)> {
    let id = args.id;
    let mode = args.mode.as_deref().map(str::trim);
    let with_id = |page: &'static str, key: &str| id.map(|id| (page, json!({ key: id })));
    // 计划里的任务带上计划：作答才算这个计划的（不带是自由练习）
    let with_plan = |mut params: Value| {
        if let Some(plan_id) = args.plan_id {
            params["planId"] = json!(plan_id);
        }
        params
    };
    match args.target.trim() {
        "word_book" => with_id("wordbook-detail", "id"),
        "word_dictation" => with_id("word-dictation", "bookId"),
        "passage" => with_id("passage-detail", "passageId"),
        "plan" => with_id("plan-detail", "planId"),
        "today_summary" => id.map(|id| {
            let mut params = json!({ "planId": id });
            if let Some(date) = args
                .date
                .as_deref()
                .map(str::trim)
                .filter(|d| !d.is_empty())
            {
                params["date"] = json!(date);
            }
            ("today-summary", params)
        }),
        "exam" => with_id("exam-detail", "examId"),
        "exam_results" => id.map(|id| ("exam-detail", json!({ "examId": id, "tab": "records" }))),
        "exam_practice" => id.map(|id| ("exam-practice", with_plan(json!({ "examId": id })))),
        "exam_attempt" => with_id("exam-practice", "attemptId"),
        "exams" => Some(("exams", Value::Null)),
        "create_exam" => Some((
            "create-exam",
            match mode {
                Some(m @ ("generate" | "transcribe")) => json!({ "mode": m }),
                _ => Value::Null,
            },
        )),
        "video" => with_id("video-editor", "videoId"),
        "dialogue_practice" => {
            let kind = args
                .kind
                .as_deref()
                .map(str::trim)
                .filter(|k| ["word_book", "passage", "video", "exam", "plan"].contains(k))?;
            let mut params = json!({ "kind": kind, "refId": id? });
            if let Some(d) = args
                .dialogue_id
                .as_deref()
                .map(str::trim)
                .filter(|d| !d.is_empty())
            {
                params["dialogueId"] = json!(d);
            }
            Some(("dialogue-practice", params))
        }
        "tag" => with_id("tag", "tagId"),
        "continue_practice" => None, // 需要会话：见 open_page 里的处理
        "passage_practice" => id.map(|id| {
            let mode = match mode {
                Some("listening") => "listening",
                Some("vocab") => "vocab",
                _ => "reading",
            };
            (
                "passage-practice",
                with_plan(json!({ "setId": id, "mode": mode })),
            )
        }),
        "word_books" => Some(("wordbooks", Value::Null)),
        "passages" => Some(("passages", Value::Null)),
        "videos" => Some(("videos", Value::Null)),
        "plans" => Some(("plans", Value::Null)),
        "calendar" => Some(("calendar", Value::Null)),
        "home" => Some(("home", Value::Null)),
        "practice_records" => Some(("practice-records", Value::Null)),
        "badges" => Some(("badges", Value::Null)),
        "jobs" => Some(("jobs", Value::Null)),
        _ => None,
    }
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SetTagsArgs {
    /// word_book / passage / video / exam
    pub kind: String,
    /// The id of the word book / passage (or scene clip) / video / exam
    pub id: i64,
    /// Tag names (1–10 characters each); replaces all tags of this material. Reuse existing tag names.
    pub tags: Vec<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RenameTagArgs {
    pub tag_id: i64,
    /// New name; renaming to an existing tag's name merges the two
    pub name: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct TagArgs {
    pub tag_id: i64,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct JobArgs {
    /// Job id from background_jobs
    pub job_id: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct TagMaterialsArgs {
    /// word_book / passage / video / exam
    pub kind: String,
    pub ids: Vec<i64>,
    /// Tag names to add (existing names preferred)
    #[serde(default)]
    pub add: Vec<String>,
    /// Tag names to remove
    #[serde(default)]
    pub remove: Vec<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ReadAloudArgs {
    /// English word or sentence
    pub text: String,
    /// Read slowly
    #[serde(default)]
    pub slow: Option<bool>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct MaterialArgs {
    /// word_book / passage (a passage or scene clip) / exam
    pub kind: String,
    pub id: i64,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SendItem {
    /// word_book / passage / clip (scene clip) / video / plan / exam
    pub kind: String,
    pub id: i64,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SendToDeviceArgs {
    /// Device fingerprint from paired_devices
    pub fingerprint: String,
    /// What to send (the materials a plan or exam uses go with it)
    pub items: Vec<SendItem>,
    /// Plans: also send the learning progress (memory levels, schedule, practice records)
    #[serde(default)]
    pub include_progress: bool,
    /// Videos: also send the original video file (large)
    #[serde(default)]
    pub include_source_video: bool,
}

#[tool_router(router = organize_router, vis = "pub(super)")]
impl PinduTools {
    #[tool(
        description = "Open a page of the app for the learner (see `target` for every page): a word book, passage, plan, video (clip editor), mock exam or tag by id; `practice` starts today's practice of a plan (plan id, same as the plan's Start button: words first, then the passage tasks due; mock exams are not included); `today_summary` shows how a plan's day went; `passage_practice` / `exam_practice` start a question set / mock exam (give plan_id when it is a plan task, so it counts for the plan); `exam_attempt` / `practice_attempt` show a finished attempt with its answers; `continue_practice` continues an unfinished word practice; `dialogue_practice` starts a voice-call dialogue practice on a material (kind + id; with dialogue_id it shows that past practice); or a list page (home, plans, calendar, word_books, passages, videos, exams, create_exam, practice_records, badges, jobs). Use when the learner asks to open / go to / start something.",
        annotations(read_only_hint = true)
    )]
    async fn open_page(
        &self,
        Parameters(args): Parameters<OpenPageArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        // 开始计划今天的练习：不是一个页面，由前端按计划卡「开始学习」的规则决定去哪（TutorBridge → startPlanPractice）
        if args.target.trim() == "practice" {
            let Some(plan_id) = args.id else {
                return failed(
                    "没能开始练习",
                    AppError::ValidationError("缺少计划 id".to_string()),
                );
            };
            let _ = self
                .app
                .emit("tutor-start-practice", json!({ "planId": plan_id }));
            // 只是请界面去开始（和计划卡的按钮一样）；今天没东西练、计划暂停等情况由界面告诉学习者
            return done(
                json!({ "requested": plan_id, "note": "The app opens today's practice for this plan, like the plan card button; if there is nothing to practise or the plan is paused, the app tells the learner." }),
                "打开今天的练习".to_string(),
                None,
            );
        }
        // 接着练没练完的那次：用 unfinished_practice 给的会话
        if args.target.trim() == "continue_practice" {
            let sessions =
                match crate::handlers::get_incomplete_practice_sessions(self.app.clone()).await {
                    Ok(s) => s,
                    Err(e) => return failed("没能查看没练完的练习", e),
                };
            let Some(s) = sessions.iter().find(|s| {
                args.session_id
                    .as_deref()
                    .is_none_or(|id| id == s.session_id)
            }) else {
                return failed(
                    "没能接着练",
                    AppError::ValidationError("没有没练完的练习".to_string()),
                );
            };
            let _ = self.app.emit(
                "tutor-open-page",
                json!({ "page": "word-practice", "params": { "planId": s.plan_id, "scheduleId": s.schedule_id, "sessionId": s.session_id } }),
            );
            return done(
                json!({ "opened": "word-practice" }),
                "接着上次的练习".to_string(),
                None,
            );
        }
        // 回看做完的一次题组练习：要先查出是哪套题、哪种练习
        if args.target.trim() == "practice_attempt" {
            let Some(attempt_id) = args.id else {
                return failed(
                    "没能打开这次练习",
                    AppError::ValidationError("缺少练习记录 id".to_string()),
                );
            };
            let attempt =
                match crate::handlers::get_passage_attempt(self.app.clone(), attempt_id).await {
                    Ok(a) => a,
                    Err(e) => return failed("没能打开这次练习", e),
                };
            if attempt.status != "completed" {
                return failed(
                    "没能打开这次练习",
                    AppError::ValidationError(
                        "这次还没做完，用 passage_practice 接着做".to_string(),
                    ),
                );
            }
            let _ = self.app.emit(
                "tutor-open-page",
                json!({ "page": "passage-practice", "params": { "setId": attempt.set_id, "mode": attempt.mode, "attemptId": attempt.id } }),
            );
            return done(
                json!({ "opened": "passage-practice" }),
                "打开了这次练习".to_string(),
                None,
            );
        }
        let Some((page, params)) = page_of(&args) else {
            return failed(
                "没能打开页面",
                AppError::ValidationError("不认识这个页面，或者缺少 id".to_string()),
            );
        };
        let _ = self
            .app
            .emit("tutor-open-page", json!({ "page": page, "params": params }));
        done(json!({ "opened": page }), "打开了页面".to_string(), None)
    }

    #[tool(
        description = "List all tags with how many word books, passages, scene clips, videos and mock exams use each.",
        annotations(read_only_hint = true)
    )]
    async fn list_tags(&self) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::get_tags(self.app.clone()).await {
            Ok(tags) => {
                let data: Vec<Value> = tags
                    .iter()
                    .map(|t| json!({ "id": t.tag.id, "name": t.tag.name, "wordBooks": t.word_books, "passages": t.passages, "clips": t.clips, "videos": t.videos, "exams": t.exams }))
                    .collect();
                done(json!(data), format!("看了标签：共 {} 个", tags.len()), None)
            }
            Err(e) => failed("没能查看标签", e),
        }
    }

    #[tool(
        description = "Set the tags of a word book, passage (or scene clip), video or mock exam (kind word_book / passage / video / exam; replaces all its tags). Prefer existing tag names from list_tags.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn set_tags(
        &self,
        Parameters(args): Parameters<SetTagsArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let ids = match self.tag_ids(&args.tags).await {
            Ok(ids) => ids,
            Err(e) => return failed("没能设置标签", e),
        };
        match crate::handlers::set_material_tags(self.app.clone(), args.kind.clone(), args.id, ids)
            .await
        {
            Ok(tags) => {
                let names: Vec<String> = tags.iter().map(|t| t.name.clone()).collect();
                let step = if names.is_empty() {
                    "去掉了标签".to_string()
                } else {
                    format!("设好了标签：{}", names.join("、"))
                };
                done(json!({ "tags": names }), step, None)
            }
            Err(e) => failed("没能设置标签", e),
        }
    }

    #[tool(
        description = "Rename a tag (renaming to an existing name merges the two tags).",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn rename_tag(
        &self,
        Parameters(args): Parameters<RenameTagArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::rename_tag(
            self.app.clone(),
            args.tag_id,
            args.name.trim().to_string(),
        )
        .await
        {
            Ok(tag) => done(
                json!({ "id": tag.id, "name": tag.name }),
                format!("标签改名为「{}」", tag.name),
                None,
            ),
            Err(e) => failed("没能改标签名", e),
        }
    }

    #[tool(
        description = "Deletes a tag (materials keep everything else). The learner is asked to confirm.",
        annotations(read_only_hint = false, destructive_hint = true)
    )]
    async fn delete_tag(
        &self,
        Parameters(args): Parameters<TagArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::delete_tag(self.app.clone(), args.tag_id).await {
            Ok(()) => done(json!({ "deleted": true }), "删除了标签".to_string(), None),
            Err(e) => failed("没能删除标签", e),
        }
    }

    #[tool(
        description = "Stop a running background job (job id from background_jobs). The learner is asked to confirm.",
        annotations(read_only_hint = false, destructive_hint = true)
    )]
    async fn stop_job(
        &self,
        Parameters(args): Parameters<JobArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let jobs = self.app.state::<crate::jobs::Jobs>();
        let Some(job) = jobs
            .list()
            .into_iter()
            .find(|j| j.id == args.job_id.trim())
            .filter(|j| j.status.is_active())
        else {
            return failed(
                "没能停止任务",
                AppError::ValidationError("没有找到这个进行中的任务".to_string()),
            );
        };
        if jobs.cancel(&job.id) {
            done(
                json!({ "stopped": job.title }),
                format!("停止了「{}」", job.title),
                None,
            )
        } else {
            failed(
                "没能停止任务",
                AppError::ValidationError("这个任务已经结束了".to_string()),
            )
        }
    }

    #[tool(
        description = "Add and / or remove tags on several materials at once (kind word_book / passage / video / exam).",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn tag_materials(
        &self,
        Parameters(args): Parameters<TagMaterialsArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let add = match self.tag_ids(&args.add).await {
            Ok(ids) => ids,
            Err(e) => return failed("没能改标签", e),
        };
        let tags = match crate::handlers::get_tags(self.app.clone()).await {
            Ok(t) => t,
            Err(e) => return failed("没能改标签", e),
        };
        let remove: Vec<i64> = tags
            .iter()
            .filter(|t| args.remove.iter().any(|n| n.trim() == t.tag.name))
            .map(|t| t.tag.id)
            .collect();
        match crate::handlers::update_material_tags(
            self.app.clone(),
            args.kind.clone(),
            args.ids.clone(),
            add,
            remove,
        )
        .await
        {
            Ok(n) => done(
                json!({ "changed": n }),
                format!("改了 {} 份素材的标签", n),
                None,
            ),
            Err(e) => failed("没能改标签", e),
        }
    }

    #[tool(
        description = "Read an English word or sentence aloud to the learner with the app's voice (plays in the app).",
        annotations(read_only_hint = true)
    )]
    async fn read_aloud(
        &self,
        Parameters(args): Parameters<ReadAloudArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let text = args.text.trim().to_string();
        if text.is_empty() || text.chars().count() > 500 {
            return failed(
                "没能朗读",
                AppError::ValidationError("要读的内容为空或太长（500 字以内）".to_string()),
            );
        }
        let style = if text.contains(' ') {
            "sentence"
        } else {
            "word"
        };
        let _ = self.app.emit(
            "tutor-speak",
            json!({ "text": text, "style": style, "slow": args.slow.unwrap_or(false) }),
        );
        done(
            json!({ "playing": true }),
            format!("读了：{}", text.chars().take(40).collect::<String>()),
            None,
        )
    }

    #[tool(
        description = "Which study plans use a word book, passage / scene clip or mock exam (kind word_book / passage / exam; check before deleting or changing it).",
        annotations(read_only_hint = true)
    )]
    async fn material_plans(
        &self,
        Parameters(args): Parameters<MaterialArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::get_material_linked_plans(
            self.app.clone(),
            args.kind.clone(),
            args.id,
        )
        .await
        {
            Ok(plans) => {
                let data: Vec<Value> = plans
                    .iter()
                    .map(|p| json!({ "id": p.id, "name": p.name, "status": p.unified_status }))
                    .collect();
                done(
                    json!(data),
                    format!("查了用到它的计划：{} 个", plans.len()),
                    None,
                )
            }
            Err(e) => failed("没能查用到它的计划", e),
        }
    }

    #[tool(
        description = "The learner's other computers paired for sending materials on the local network (「附近的设备」): name, system, whether it is online now, and whether sending is turned on here. Pairing itself is done in Settings → 附近的设备.",
        annotations(read_only_hint = true)
    )]
    async fn paired_devices(&self) -> Result<CallToolResult, ErrorData> {
        let status = match crate::handlers::get_lan_status(self.app.clone()).await {
            Ok(s) => s,
            Err(e) => return failed("没能查看附近的设备", e),
        };
        let devices = match crate::handlers::get_paired_devices(self.app.clone()).await {
            Ok(d) => d,
            Err(e) => return failed("没能查看附近的设备", e),
        };
        let list: Vec<Value> = devices
            .iter()
            .map(|d| json!({ "fingerprint": d.fingerprint, "name": d.alias, "os": d.os, "online": d.online, "lastSeen": d.last_seen_at }))
            .collect();
        let online = devices.iter().filter(|d| d.online).count();
        done(
            json!({ "enabled": status.enabled, "running": status.running, "error": status.error, "devices": list }),
            format!("看了配对过的设备：{} 台，{} 台在线", devices.len(), online),
            None,
        )
    }

    #[tool(
        description = "Send word books, passages, scene clips, videos, study plans or mock exams to one of the learner's paired computers (same as 「发送到其他电脑…」). Runs in the background; the other computer has to accept it there first. You get a notice when it is done.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn send_to_device(
        &self,
        Parameters(args): Parameters<SendToDeviceArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let request = crate::types::lan::StartTransferRequest {
            fingerprint: args.fingerprint.trim().to_string(),
            items: args
                .items
                .iter()
                .map(|i| crate::services::lan_export::ExportItem {
                    kind: i.kind.trim().to_string(),
                    id: i.id,
                })
                .collect(),
            include_progress: args.include_progress,
            include_source_video: args.include_source_video,
        };
        match crate::handlers::start_lan_transfer(self.app.clone(), request).await {
            Ok(job) => {
                crate::mcp::job_notice::track(&job, true);
                done(
                    json!({ "jobId": job, "note": "Waiting for the other computer to accept; you will get a notice when it finishes." }),
                    format!("开始发送 {} 份内容（等对方接收）", args.items.len()),
                    None,
                )
            }
            Err(e) => failed("没能发送", e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(v: Value) -> Option<(&'static str, Value)> {
        page_of(&serde_json::from_value::<OpenPageArgs>(v).unwrap())
    }

    /// 目标对应的页面键与参数要和 navigation.ts 的路由表一致
    #[test]
    fn page_targets_map_to_routes() {
        assert_eq!(
            open(json!({ "target": "exam_practice", "id": 3, "plan_id": 9 })),
            Some(("exam-practice", json!({ "examId": 3, "planId": 9 })))
        );
        assert_eq!(
            open(json!({ "target": "exam_practice", "id": 3 })),
            Some(("exam-practice", json!({ "examId": 3 })))
        );
        assert_eq!(
            open(json!({ "target": "passage_practice", "id": 5, "mode": "vocab", "plan_id": 2 })),
            Some((
                "passage-practice",
                json!({ "setId": 5, "mode": "vocab", "planId": 2 })
            ))
        );
        assert_eq!(
            open(json!({ "target": "exam_results", "id": 4 })),
            Some(("exam-detail", json!({ "examId": 4, "tab": "records" })))
        );
        assert_eq!(
            open(json!({ "target": "today_summary", "id": 7, "date": "2026-11-28" })),
            Some((
                "today-summary",
                json!({ "planId": 7, "date": "2026-11-28" })
            ))
        );
        assert_eq!(
            open(json!({ "target": "today_summary", "id": 7 })),
            Some(("today-summary", json!({ "planId": 7 })))
        );
        assert_eq!(
            open(json!({ "target": "create_exam", "mode": "transcribe" })),
            Some(("create-exam", json!({ "mode": "transcribe" })))
        );
        assert_eq!(
            open(json!({ "target": "create_exam", "mode": "other" })),
            Some(("create-exam", Value::Null))
        );
        assert_eq!(
            open(json!({ "target": "word_dictation", "id": 1 })),
            Some(("word-dictation", json!({ "bookId": 1 })))
        );
        assert_eq!(
            open(json!({ "target": "tag", "id": 6 })),
            Some(("tag", json!({ "tagId": 6 })))
        );
        for (target, page) in [
            ("exams", "exams"),
            ("practice_records", "practice-records"),
            ("badges", "badges"),
            ("jobs", "jobs"),
        ] {
            assert_eq!(open(json!({ "target": target })), Some((page, Value::Null)));
        }
        assert_eq!(
            open(json!({ "target": "dialogue_practice", "kind": "plan", "id": 3 })),
            Some(("dialogue-practice", json!({ "kind": "plan", "refId": 3 })))
        );
        assert_eq!(
            open(
                json!({ "target": "dialogue_practice", "kind": "word_book", "id": 2, "dialogue_id": "abc" })
            ),
            Some((
                "dialogue-practice",
                json!({ "kind": "word_book", "refId": 2, "dialogueId": "abc" })
            ))
        );
        assert_eq!(
            open(json!({ "target": "dialogue_practice", "id": 2 })),
            None
        );
        assert_eq!(
            open(json!({ "target": "dialogue_practice", "kind": "tag", "id": 2 })),
            None
        );
        // 要 id 的目标缺 id、不认识的目标：打不开
        assert_eq!(open(json!({ "target": "exam" })), None);
        assert_eq!(open(json!({ "target": "settings" })), None);
    }
}
