//! 短文与题组

use super::*;

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PassageWordsToBookArgs {
    pub passage_id: i64,
    pub book_id: i64,
    /// Words from passage_new_words / the passage vocabulary
    pub words: Vec<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ListPassagesArgs {
    /// Only passages written from this word book
    #[serde(default)]
    pub book_id: Option<i64>,
    /// generated / imported
    #[serde(default)]
    pub origin: Option<String>,
    /// Text in the title
    #[serde(default)]
    pub search: Option<String>,
}

#[tool_router(router = passages_router, vis = "pub(super)")]
impl PinduTools {
    #[tool(
        description = "List the learner's passages (id, title, level, vocabulary, question sets). Filter by word book (passages written from it), origin (generated = written by AI, imported = from the learner's material) or a search text in the title.",
        annotations(read_only_hint = true)
    )]
    async fn list_passages(
        &self,
        Parameters(args): Parameters<ListPassagesArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let origin = args
            .origin
            .as_deref()
            .filter(|o| matches!(*o, "generated" | "imported"));
        match self.passages().list(args.book_id, None, origin).await {
            Ok(list) => {
                let query = args
                    .search
                    .as_deref()
                    .map(|q| q.trim().to_lowercase())
                    .filter(|q| !q.is_empty());
                let shown: Vec<&crate::types::passage::PassageSummary> = list
                    .iter()
                    .filter(|p| {
                        query
                            .as_ref()
                            .is_none_or(|q| p.title.to_lowercase().contains(q))
                    })
                    .collect();
                let data: Vec<Value> = shown
                    .iter()
                    .map(|p| {
                        json!({ "id": p.id, "title": p.title, "level": p.level, "words": p.word_count, "origin": p.origin,
                                "questionSets": p.question_sets,
                                "vocabulary": p.target_words.iter().map(|w| w.word.clone()).collect::<Vec<_>>() })
                    })
                    .collect();
                done(json!(data), format!("看了短文库：{} 篇", shown.len()), None)
            }
            Err(e) => failed("没能查看短文库", e),
        }
    }

    #[tool(
        description = "Read one passage: sentences with Chinese translation, and its vocabulary.",
        annotations(read_only_hint = true)
    )]
    async fn get_passage(
        &self,
        Parameters(args): Parameters<PassageArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match self.passages().get(args.passage_id).await {
            Ok(p) => {
                let sentences: Vec<Value> = p
                    .sentences
                    .iter()
                    .enumerate()
                    .map(|(i, s)| json!({ "index": i, "en": s.en, "zh": s.zh }))
                    .collect();
                let vocabulary: Vec<Value> = p
                    .target_words
                    .iter()
                    .map(|w| json!({ "word": w.word, "meaning": w.meaning }))
                    .collect();
                let step = format!("读了短文《{}》", p.title);
                done(
                    json!({ "id": p.id, "title": p.title, "level": p.level, "sentences": sentences, "vocabulary": vocabulary,
                            "questionSets": p.question_sets.iter().map(|q| json!({ "id": q.id, "name": q.name, "mode": q.mode, "attempts": q.completed_attempts })).collect::<Vec<_>>(), "scene": p.scene }),
                    step,
                    None,
                )
            }
            Err(e) => failed("没能打开这篇短文", e),
        }
    }

    #[tool(
        description = "Save an English passage to the learner's library, kept exactly as given: a passage you wrote for the learner (based on everything discussed), or a text the learner shared. Give the words it is for in `vocabulary`, in dictionary form (\"come up\", not \"came up\"); each must appear in the text (any form). Translation (and a title if empty) is added in the background.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn save_passage(
        &self,
        Parameters(args): Parameters<SavePassageArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        // 词汇须出现在正文里（按词形，词组可变形）：没出现的退回给 AI 老师改
        let missing = missing_vocabulary(&args.text, &args.vocabulary);
        if !missing.is_empty() {
            let (model, step) = vocabulary_revision(&missing);
            return needs_revision(model, step);
        }
        let preview_result = crate::handlers::prepare_passage_import(
            self.app.clone(),
            serde_json::from_value(json!({ "text": args.text, "targetWords": 450 }))
                .map_err(|e| ErrorData::internal_error(e.to_string(), None))?,
        )
        .await;
        let preview = match preview_result {
            Ok(p) => p,
            Err(e) => return failed("没能存成短文", e),
        };
        let title = args
            .title
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string);
        // AI 老师写的是一篇：预处理按篇幅拆开的合回一篇
        let sentences: Vec<crate::types::passage::ImportSentence> = preview
            .items
            .iter()
            .flat_map(|item| item.sentences.clone())
            .collect();
        if sentences.is_empty() {
            return failed(
                "没能存成短文",
                AppError::ValidationError("正文里没有英文句子".to_string()),
            );
        }
        let vocabulary: Vec<crate::types::passage::ImportWord> = args
            .vocabulary
            .iter()
            .filter(|w| !w.word.trim().is_empty())
            .map(|w| crate::types::passage::ImportWord {
                word: crate::types::wordbook::normalize_vocab(w.word.trim()),
                meaning: w.meaning.clone().filter(|m| !m.trim().is_empty()),
                forms: Vec::new(),
            })
            .collect();
        let items = vec![crate::types::passage::ImportPassageRequest {
            title: title.clone(),
            sentences,
            source_label: "AI 老师".to_string(),
            book_ids: args.book_ids.clone(),
            // 给了词汇就用这些；没给时让 AI 挑重点词
            ai_key_words: vocabulary.is_empty(),
            words: vocabulary,
        }];
        match crate::handlers::start_passage_import(
            self.app.clone(),
            crate::types::passage::ImportPassagesRequest { items },
        )
        .await
        {
            Ok(job) => {
                // 结束时通知这个对话（AI 老师接着说）
                crate::mcp::job_notice::track(&job, true);
                let name = title.clone().unwrap_or_else(|| "新短文".to_string());
                let step = format!("存成短文《{}》，后台在翻译", name);
                let output = json!({ "kind": "passage", "title": name, "meta": format!("约 {} 词", preview.total_words), "jobId": job });
                done(
                    json!({ "words": preview.total_words, "jobId": job, "note": "Not in the library yet: the passage is created when the background translation finishes, and you will get a notice with its id. Until then it has no id, so question sets or study plans for it have to wait for that notice." }),
                    step,
                    Some(output),
                )
            }
            Err(e) => failed("没能存成短文", e),
        }
    }

    #[tool(
        description = "Generate a question set for a passage in the library: reading comprehension, listening, or vocab (all-English word-meaning practice on the passage's vocabulary). A word book can get vocab sets too (pass word_book_id instead of passage_id). Runs in the background.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn create_question_set(
        &self,
        Parameters(args): Parameters<QuestionSetArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let mut args = args;
        // 词汇本出题（D69）：先准备它的练习载体，只出词汇理解题
        if let Some(book_id) = args.word_book_id {
            match crate::handlers::prepare_word_book_practice(self.app.clone(), book_id).await {
                Ok(id) => {
                    args.passage_id = id;
                    args.mode = Some("vocab".to_string());
                }
                Err(e) => return failed("没能给这个词汇本准备出题", e),
            }
        }
        let passage = match self.passages().get(args.passage_id).await {
            Ok(p) => p,
            Err(e) => return failed("没能打开这篇短文", e),
        };
        // 写错的题型退回让模型改，不悄悄当成阅读（没写才默认阅读）
        let mode = match question_mode(args.mode.as_deref()) {
            Ok(mode) => mode,
            Err(message) => return needs_revision(message, "核对题型后重新出题".to_string()),
        };
        let difficulty = args
            .difficulty
            .clone()
            .unwrap_or_else(|| "standard".to_string());
        let spec = if mode == "vocab" {
            let (meaning, context, synonym, fill, groups) = vocab_counts(&args);
            json!({
                "cloze": 0, "choice": 0, "trueFalse": 0, "open": 0,
                "wordMeaning": meaning, "wordContext": context, "wordSynonym": synonym,
                "wordFill": fill, "wordMatch": groups,
                "difficulty": difficulty,
            })
        } else {
            let counts = question_counts(&args);
            json!({
                "cloze": counts.cloze, "choice": counts.choice,
                "trueFalse": counts.true_false, "open": counts.open,
                "difficulty": difficulty,
            })
        };
        let request = match serde_json::from_value(
            json!({ "passageId": args.passage_id, "mode": mode, "name": null, "spec": spec }),
        ) {
            Ok(r) => r,
            Err(e) => return Err(ErrorData::internal_error(e.to_string(), None)),
        };
        let label = match mode {
            "listening" => "听力",
            "vocab" => "词汇理解",
            _ => "阅读理解",
        };
        match crate::handlers::start_question_set_generation(self.app.clone(), request).await {
            Ok(job) => {
                // 结束时通知这个对话（AI 老师接着说）
                crate::mcp::job_notice::track(&job, true);
                let output = json!({ "kind": "questions", "id": passage.id, "title": format!("{}题", label),
                                     "meta": format!("《{}》", passage.title), "jobId": job });
                done(
                    json!({ "jobId": job, "note": "Not ready yet: the questions are being written in the background; you will get a notice when the set is ready." }),
                    format!("开始为《{}》出{}题", passage.title, label),
                    Some(output),
                )
            }
            Err(e) => failed("没能开始出题", e),
        }
    }

    #[tool(
        description = "Change a passage's title, level (a1 / a2 / b1 / b2) or scene description. Only the fields you give are changed.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn update_passage(
        &self,
        Parameters(args): Parameters<UpdatePassageArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let request = crate::types::passage::UpdatePassageInfoRequest {
            passage_id: args.passage_id,
            title: args.title.clone().map(|t| t.trim().to_string()),
            level: args.level.as_deref().map(|l| l.trim().to_lowercase()),
            scene: args.scene.clone(),
        };
        match crate::handlers::update_passage_info(self.app.clone(), request).await {
            Ok(p) => done(
                json!({ "id": p.id, "title": p.title, "level": p.level }),
                format!("改好了短文《{}》", p.title),
                Some(json!({ "kind": "passage", "id": p.id, "title": p.title })),
            ),
            Err(e) => failed("没能修改短文", e),
        }
    }

    #[tool(
        description = "Fix the Chinese translation of one sentence of a passage (index from get_passage, 0-based).",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn update_translation(
        &self,
        Parameters(args): Parameters<TranslationArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::update_passage_translation(
            self.app.clone(),
            args.passage_id,
            args.index,
            args.zh.trim().to_string(),
        )
        .await
        {
            Ok(p) => done(
                json!({ "updated": true }),
                format!("改了《{}》第 {} 句的译文", p.title, args.index + 1),
                None,
            ),
            Err(e) => failed("没能修改译文", e),
        }
    }

    #[tool(
        description = "Change a passage's vocabulary (the words it is for): add words that appear in the text (any form), and / or remove words.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn set_passage_vocabulary(
        &self,
        Parameters(args): Parameters<PassageVocabularyArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let mut added = Vec::new();
        let mut problems = Vec::new();
        for word in args.add.iter().map(|w| w.trim()).filter(|w| !w.is_empty()) {
            match crate::handlers::add_passage_target_word(
                self.app.clone(),
                args.passage_id,
                word.to_string(),
                None,
            )
            .await
            {
                Ok(_) => added.push(word.to_string()),
                Err(e) => problems.push(format!("{}：{}", word, e.user_message())),
            }
        }
        let mut removed = Vec::new();
        for word in args
            .remove
            .iter()
            .map(|w| w.trim())
            .filter(|w| !w.is_empty())
        {
            match crate::handlers::remove_passage_target_word(
                self.app.clone(),
                args.passage_id,
                word.to_string(),
            )
            .await
            {
                Ok(_) => removed.push(word.to_string()),
                Err(e) => problems.push(format!("{}：{}", word, e.user_message())),
            }
        }
        let mut step = Vec::new();
        if !added.is_empty() {
            step.push(format!("加了 {}", preview(&added, 3)));
        }
        if !removed.is_empty() {
            step.push(format!("去掉了 {}", preview(&removed, 3)));
        }
        if step.is_empty() {
            step.push("词汇没有变化".to_string());
        }
        done(
            json!({ "added": added, "removed": removed, "problems": problems }),
            format!("改了短文的词汇：{}", step.join("，")),
            None,
        )
    }

    #[tool(
        description = "Deletes a passage with its question sets and practice records. Not allowed while an unfinished study plan uses it. The learner is asked to confirm.",
        annotations(read_only_hint = false, destructive_hint = true)
    )]
    async fn delete_passage(
        &self,
        Parameters(args): Parameters<PassageArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let title = self
            .passages()
            .get(args.passage_id)
            .await
            .map(|p| p.title)
            .unwrap_or_default();
        match crate::handlers::delete_passage(self.app.clone(), args.passage_id).await {
            Ok(()) => done(
                json!({ "deleted": true }),
                format!("删除了短文《{}》", title),
                None,
            ),
            Err(e) => failed("没能删除短文", e),
        }
    }

    #[tool(
        description = "Read a question set: questions, options, answers and explanations (to go through it with the learner).",
        annotations(read_only_hint = true)
    )]
    async fn get_question_set(
        &self,
        Parameters(args): Parameters<QuestionSetIdArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::get_question_set(self.app.clone(), args.set_id).await {
            Ok(set) => {
                let questions: Vec<Value> = set
                    .questions
                    .iter()
                    .map(|q| json!({ "kind": q.kind, "stem": q.stem, "options": q.options, "answer": q.answer,
                                     "explanation": q.explanation, "referenceAnswer": q.reference_answer }))
                    .collect();
                done(
                    json!({ "id": set.id, "name": set.name, "mode": set.mode, "questions": questions, "clozeBank": set.cloze_bank }),
                    format!("看了题组「{}」：{} 题", set.name, set.questions.len()),
                    None,
                )
            }
            Err(e) => failed("没能打开题组", e),
        }
    }

    #[tool(
        description = "Rename a question set.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn rename_question_set(
        &self,
        Parameters(args): Parameters<RenameSetArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::rename_question_set(
            self.app.clone(),
            args.set_id,
            args.name.trim().to_string(),
        )
        .await
        {
            Ok(set) => done(
                json!({ "name": set.name }),
                format!("题组改名为「{}」", set.name),
                None,
            ),
            Err(e) => failed("没能改题组名", e),
        }
    }

    #[tool(
        description = "Deletes a question set with its practice records. Not allowed while an unfinished study plan uses it. The learner is asked to confirm.",
        annotations(read_only_hint = false, destructive_hint = true)
    )]
    async fn delete_question_set(
        &self,
        Parameters(args): Parameters<QuestionSetIdArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::delete_question_set(self.app.clone(), args.set_id).await {
            Ok(()) => done(json!({ "deleted": true }), "删除了题组".to_string(), None),
            Err(e) => failed("没能删除题组", e),
        }
    }

    #[tool(
        description = "Reading / listening / vocab practice results overall: how many passages and question sets, attempts, average scores. For single attempts use practice_records.",
        annotations(read_only_hint = true)
    )]
    async fn passage_results(&self) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::get_passage_statistics(self.app.clone(), None).await {
            Ok(stats) => done(
                serde_json::to_value(&stats).unwrap_or(Value::Null),
                "看了短文练习的成绩".to_string(),
                None,
            ),
            Err(e) => failed("没能查看短文练习成绩", e),
        }
    }

    #[tool(
        description = "Question set practice records (passages, scene clips and word books' vocab sets; in study plans and free practice): each attempt's date, score %, time, where it was done, unfinished ones first (status filters; total + offset to page). Also stats for the same scope: average / best / latest score, accuracy per question type, words got wrong most in vocab sets. Use practice_attempt to go through one attempt question by question.",
        annotations(read_only_hint = true)
    )]
    async fn practice_records(
        &self,
        Parameters(args): Parameters<PracticeRecordsArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let query = crate::types::passage::PracticeRecordQuery {
            passage_id: args.passage_id,
            set_id: args.set_id,
            word_book_id: args.word_book_id,
            kind: args.kind.clone(),
            mode: args.mode.clone(),
            source: args.source.clone(),
            status: args.status.clone(),
            limit: Some(args.limit.unwrap_or(10).clamp(1, 50)),
            offset: args.offset.filter(|o| *o > 0),
        };
        // 统计与列表同一范围（素材种类、来源也跟着筛）
        let stats_query = crate::types::passage::PracticeStatsQuery {
            passage_id: args.passage_id,
            word_book_id: args.word_book_id,
            set_id: args.set_id,
            mode: args.mode,
            kind: args.kind,
            source: args.source,
        };
        let page = match crate::handlers::get_practice_records(self.app.clone(), query).await {
            Ok(p) => p,
            Err(e) => return failed("没能查看练习记录", e),
        };
        let stats = match crate::handlers::get_practice_stats(self.app.clone(), stats_query).await {
            Ok(s) => s,
            Err(e) => return failed("没能查看练习统计", e),
        };
        let records: Vec<Value> = page
            .items
            .iter()
            .map(|r| {
                json!({ "attemptId": r.attempt_id, "material": r.passage_title, "kind": r.kind, "passageId": r.passage_id,
                        "setId": r.set_id, "setName": r.set_name, "mode": r.mode, "status": r.status,
                        "plan": r.plan_name, "inPlan": r.plan_id.is_some(), "percent": r.percent.map(f64::round),
                        "objective": format!("{}/{}", r.objective_correct, r.objective_total),
                        "open": r.open_total.map(|t| format!("{}/{}", r.open_score.map(|s| s.to_string()).unwrap_or("?".into()), t)),
                        // 开放题还没评出分数：成绩只算了客观题，不算高分（D93）
                        "awaitingGrade": r.status == "completed" && r.open_total.is_some() && r.open_score.is_none(),
                        "minutes": (r.active_time as f64 / 60000.0 * 10.0).round() / 10.0,
                        "at": r.completed_at.as_ref().unwrap_or(&r.started_at) })
            })
            .collect();
        let round = |p: Option<f64>| p.map(f64::round);
        done(
            json!({ "total": page.total, "records": records,
                    "stats": { "attempts": stats.attempts, "unfinished": stats.unfinished,
                               "averagePercent": round(stats.average_percent), "bestPercent": round(stats.best_percent),
                               "latestPercent": round(stats.latest_percent),
                               "byKind": stats.by_kind.iter().map(|k| json!({ "kind": k.kind, "answered": k.answered, "rate": k.rate.round() })).collect::<Vec<_>>(),
                               "wrongWords": stats.wrong_words } }),
            format!("看了练习记录：{} 次", page.total),
            None,
        )
    }

    #[tool(
        description = "One practice attempt question by question: the question, the learner's answer, the correct answer, right or wrong, explanation (open questions: score and feedback). attempt_id from practice_records.",
        annotations(read_only_hint = true)
    )]
    async fn practice_attempt(
        &self,
        Parameters(args): Parameters<AttemptIdArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let attempt =
            match crate::handlers::get_passage_attempt(self.app.clone(), args.attempt_id).await {
                Ok(a) => a,
                Err(e) => return failed("没能打开这次练习", e),
            };
        let set = match crate::handlers::get_question_set(self.app.clone(), attempt.set_id).await {
            Ok(s) => s,
            Err(e) => return failed("没能打开这次练习的题组", e),
        };
        let questions: Vec<Value> = set
            .questions
            .iter()
            .map(|q| {
                let cloze = attempt.cloze_results.iter().find(|r| r.question_id == q.id);
                let result = attempt.question_results.iter().find(|r| r.question_id == q.id);
                let given = cloze.map(|r| r.given.clone()).or_else(|| result.map(|r| r.given.clone()));
                let correct = cloze.map(|r| r.correct).or_else(|| result.and_then(|r| r.correct));
                json!({ "kind": q.kind, "word": q.word, "stem": q.stem, "options": q.options, "answer": q.answer,
                        "given": given, "correct": correct, "explanation": q.explanation,
                        "score": result.and_then(|r| r.score), "feedback": result.and_then(|r| r.feedback.clone()),
                        "referenceAnswer": q.reference_answer })
            })
            .collect();
        let percent = (attempt.status == "completed").then(|| {
            crate::services::practice_records::attempt_percent(
                attempt.objective_correct,
                attempt.objective_total,
                attempt.open_score,
                attempt.open_total,
            )
            .round()
        });
        done(
            json!({ "setName": set.name, "mode": attempt.mode, "status": attempt.status, "percent": percent,
                    "completedAt": attempt.completed_at, "note": "choice answers are option indexes (0-based)",
                    "questions": questions }),
            format!("看了「{}」的一次练习", set.name),
            None,
        )
    }

    #[tool(
        description = "Key words of a passage that are not in any word book yet (word, meaning) — candidates to collect.",
        annotations(read_only_hint = true)
    )]
    async fn passage_new_words(
        &self,
        Parameters(args): Parameters<PassageArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::get_passage_new_words(self.app.clone(), args.passage_id).await {
            Ok(words) => {
                let data: Vec<Value> = words
                    .iter()
                    .map(|w| json!({ "word": w.word, "meaning": w.meaning }))
                    .collect();
                done(
                    json!(data),
                    format!("看了短文里还没收进词汇本的词：{} 个", words.len()),
                    None,
                )
            }
            Err(e) => failed("没能查看短文的生词", e),
        }
    }

    #[tool(
        description = "Add key words of a passage to a word book (spelling analysis runs first, so this can take a while; when it returns the words are in the book and linked to the passage's vocabulary).",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn add_passage_words_to_book(
        &self,
        Parameters(args): Parameters<PassageWordsToBookArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let request = crate::types::passage::AddPassageWordsRequest {
            passage_id: args.passage_id,
            book_id: args.book_id,
            words: args
                .words
                .iter()
                .map(|w| w.trim().to_string())
                .filter(|w| !w.is_empty())
                .collect(),
        };
        match crate::handlers::add_passage_words_to_book(self.app.clone(), request).await {
            Ok(ids) => {
                let book = self
                    .word_books()
                    .get_word_book(args.book_id)
                    .await
                    .map(|b| b.title)
                    .unwrap_or_default();
                done(
                    json!({ "inBook": ids.len() }),
                    format!("把短文里的 {} 个词加进了《{}》", ids.len(), book),
                    Some(
                        json!({ "kind": "words", "id": args.book_id, "title": preview(&args.words, 3), "meta": format!("加进《{}》", book) }),
                    ),
                )
            }
            Err(e) => failed("没能把这些词加进词汇本", e),
        }
    }

    #[tool(
        description = "Prepare word cards (spelling, phonetic, examples) for a passage's vocabulary that is not in any word book, so the learner can tap them while reading. Runs in the background.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn prepare_word_cards(
        &self,
        Parameters(args): Parameters<PassageArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        match crate::handlers::start_word_cards(self.app.clone(), args.passage_id).await {
            Ok(Some(job)) => {
                crate::mcp::job_notice::track(&job, false);
                done(
                    json!({ "started": true, "jobId": job, "note": "Not ready yet: the cards are prepared in the background." }),
                    "开始准备单词卡（后台进行）".to_string(),
                    None,
                )
            }
            Ok(None) => done(
                json!({ "started": false, "note": "All word cards are ready." }),
                "单词卡都已准备好".to_string(),
                None,
            ),
            Err(e) => failed("没能准备单词卡", e),
        }
    }
}

/// 出题数量
#[derive(Debug, PartialEq)]
struct QuestionCounts {
    choice: i64,
    true_false: i64,
    cloze: i64,
    open: i64,
}

/// 各题型数量：给了任何一项时，没给的都是 0（老师说「出 3 道题」只传 choice=3，不再默认补 2 道判断）；一项都没给时出 3 道选择 + 2 道判断
fn question_counts(args: &QuestionSetArgs) -> QuestionCounts {
    let given = [args.choice, args.true_false, args.cloze, args.open];
    if given.iter().all(Option::is_none) {
        return QuestionCounts {
            choice: 3,
            true_false: 2,
            cloze: 0,
            open: 0,
        };
    }
    QuestionCounts {
        choice: args.choice.unwrap_or(0),
        true_false: args.true_false.unwrap_or(0),
        cloze: args.cloze.unwrap_or(0),
        open: args.open.unwrap_or(0),
    }
}

/// 题组方式：没写是阅读；写了就只能是 reading / listening / vocab，写错的返回给模型看的说明
fn question_mode(mode: Option<&str>) -> Result<&'static str, String> {
    match mode.map(str::trim) {
        None | Some("") | Some("reading") => Ok("reading"),
        Some("listening") => Ok("listening"),
        Some("vocab") => Ok("vocab"),
        Some(other) => Err(format!(
            "mode must be \"reading\", \"listening\" or \"vocab\", got \"{other}\". Nothing was created; call again with a valid mode."
        )),
    }
}

/// 词汇理解的题量（看词选释义, 语境义, 近义替换, 选词完成句子, 配对组数）：给了任何一项时没给的都是 0；
/// 一项都没给时 3 + 3 + 2 + 2 道、配对 1 组
fn vocab_counts(args: &QuestionSetArgs) -> (i64, i64, i64, i64, i64) {
    let given = [
        args.word_meaning,
        args.word_context,
        args.word_synonym,
        args.word_fill,
        args.word_match,
    ];
    if given.iter().all(Option::is_none) {
        return (3, 3, 2, 2, 1);
    }
    (
        args.word_meaning.unwrap_or(0),
        args.word_context.unwrap_or(0),
        args.word_synonym.unwrap_or(0),
        args.word_fill.unwrap_or(0),
        args.word_match.unwrap_or(0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn question_mode_rejects_unknown_values() {
        assert_eq!(question_mode(None), Ok("reading"));
        assert_eq!(question_mode(Some("reading")), Ok("reading"));
        assert_eq!(question_mode(Some("listening")), Ok("listening"));
        assert_eq!(question_mode(Some("vocab")), Ok("vocab"));
        assert!(question_mode(Some("listen")).is_err());
        assert!(question_mode(Some("Listening")).is_err());
    }

    fn args(v: Value) -> QuestionSetArgs {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn question_counts_left_out_types_are_zero() {
        let only_choice = question_counts(&args(json!({ "passage_id": 1, "choice": 3 })));
        assert_eq!(
            only_choice,
            QuestionCounts {
                choice: 3,
                true_false: 0,
                cloze: 0,
                open: 0
            }
        );
        let none = question_counts(&args(json!({ "passage_id": 1, "mode": "listening" })));
        assert_eq!(
            none,
            QuestionCounts {
                choice: 3,
                true_false: 2,
                cloze: 0,
                open: 0
            }
        );
    }
}
