mod agent;
mod app_paths;
mod database;
mod dictation;
mod error;
mod exam;
mod handlers;
mod jobs;
mod lan;
mod lemma;
mod local_tts;
mod log_bridge;
mod logger;
mod main_window;
mod mcp;
mod media;
mod media_server;
#[cfg(target_os = "macos")]
mod menu;
mod model_download;
mod net_error;
mod onnx_runtime;
mod process;
mod pronunciation;
mod repositories;
mod services;
mod startup;
mod time;
mod types;

mod prompts;

#[cfg(test)]
mod test_support;

use handlers::*;
use tauri::Manager;

/// 局域网设备互传的变化转成前端事件（lan/）
fn lan_events(app: &tauri::AppHandle) -> lan::EventSink {
    let app = app.clone();
    std::sync::Arc::new(move |event| {
        use tauri::Emitter;
        let _ = match event {
            lan::LanEvent::NearbyChanged => app.emit("lan-nearby-changed", ()),
            lan::LanEvent::PairedChanged => app.emit("lan-paired-changed", ()),
            lan::LanEvent::PairRequest(r) => app.emit("lan-pair-request", r),
            lan::LanEvent::PairRequestClosed(c) => app.emit("lan-pair-request-closed", c),
            lan::LanEvent::PairingResult(r) => app.emit("lan-pairing-result", r),
            lan::LanEvent::TransferOffer(o) => app.emit("lan-transfer-offer", o),
            lan::LanEvent::TransferClosed(c) => app.emit("lan-transfer-closed", c),
        };
    })
}

/// 后台任务的日志：提交（INFO）、成功（INFO）、取消（INFO）、失败（ERROR，附错误）。
/// 进度更新也会走 emit，只在这几个状态各记一次（排队只在提交时出现一次，结束状态只出现一次）。
fn log_job(app: &tauri::AppHandle, job: &jobs::Job) {
    let Some(logger) = app.try_state::<logger::Logger>() else {
        return;
    };
    let head = format!("[{}] {}「{}」", job.id, job.kind, job.title);
    match job.status {
        jobs::JobStatus::Queued => logger.info("JOB", &format!("{} 已提交", head)),
        jobs::JobStatus::Running => {}
        jobs::JobStatus::Succeeded => logger.info(
            "JOB",
            &format!(
                "{} 完成（{} → {}）",
                head,
                job.started_at.as_deref().unwrap_or("—"),
                job.finished_at.as_deref().unwrap_or("—")
            ),
        ),
        jobs::JobStatus::Cancelled => logger.info("JOB", &format!("{} 已取消", head)),
        jobs::JobStatus::Failed => logger.error(
            "JOB",
            &format!("{} 失败", head),
            job.error.as_ref().map(|e| e.to_string()).as_deref(),
        ),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    // 发布版同一时间只运行一个实例（必须最先注册）：再次打开时把已有窗口带到前面，
    // 避免新旧两个版本同时打开、同时升级同一个数据库。开发版不限制，便于和安装版并存
    #[cfg(not(debug_assertions))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        }
    }));
    // macOS 菜单栏换成中文（Windows / Linux 不显示菜单栏）
    #[cfg(target_os = "macos")]
    let builder = builder.menu(menu::build);
    #[cfg(target_os = "macos")]
    let builder = builder.on_menu_event(|app, event| {
        use tauri::Emitter;
        if event.id() == menu::CHECK_UPDATE_ID {
            let _ = app.emit("menu-check-update", ());
        } else if event.id() == menu::SHOW_JOBS_ID {
            let _ = app.emit("menu-show-jobs", ());
        } else if event.id() == menu::QUIT_ID && !handlers::intercept_quit(app) {
            app.exit(0);
        }
    });
    builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(handlers::PendingUpdate::default())
        .manage(handlers::QuitGuard::default())
        .manage(agent::chat::ChatHub::new())
        .manage(services::dialogue::DialogueHub::default())
        .plugin(tauri_plugin_process::init())
        // 关窗（Windows 的关闭按钮 / Alt+F4、macOS 的红色按钮 / ⌘W）：有后台任务在跑时先请用户确认，
        // 有没存的内容时先请前端保存（前端确认或存完后调用 quit_app，见 handlers/jobs.rs）
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if handlers::intercept_quit(window.app_handle()) {
                    api.prevent_close();
                }
            }
        })
        .setup(|app| {
            // 后台任务：变化经 job-updated 事件推给前端（jobs.rs）
            let emitter = app.handle().clone();
            app.manage(jobs::Jobs::new(move |job| {
                use tauri::Emitter;
                log_job(&emitter, job);
                // AI 老师发起的任务结束时通知那个对话
                mcp::job_notice::on_job(&emitter, job);
                let _ = emitter.emit(jobs::EVENT, job);
            }));

            // 获取主窗口并打开开发者工具
            #[cfg(debug_assertions)]
            {
                let window = app.get_webview_window("main").unwrap();
                window.open_devtools();
            }

            // 数据目录（发布版按 identifier 定位；开发版独立目录；可用 PINDU_DATA_DIR 覆盖），见 app_paths.rs
            // 目录或日志初始化失败也不崩溃：日志退到临时目录，前端显示错误页
            let (dirs, logger, early_failure) = startup::prepare(app.handle());
            // tracing / log / panic 都接进同一个日志（log_bridge.rs）
            log_bridge::install(&logger);
            logger.info(
                "APP",
                &format!("Application starting up (v{})", app.package_info().version),
            );
            logger.info(
                "APP",
                &format!("App data directory: {}", dirs.data.display()),
            );
            // 运行环境（系统版本要起子进程读，放到后台，不拖慢启动）
            tauri::async_runtime::spawn(log_environment(logger.clone()));
            #[cfg(debug_assertions)]
            logger.info("APP", "Running in development mode with DevTools enabled");

            // 启动进度：窗口先显示启动画面（index.html），数据库在后台打开（startup::StartupState）
            app.manage(startup::StartupState::default());
            app.manage(logger.clone());
            app.manage(dirs.clone());
            // 发音评估、语音输入用的 ONNX Runtime：记下随应用分发的库在哪（第一次用时才加载）
            onnx_runtime::locate(app.path().resource_dir().ok());

            // 视频库的文件经本机媒体服务给播放器（media_server.rs）；启动失败只影响视频播放
            match tauri::async_runtime::block_on(media_server::MediaServer::start(
                dirs.data.join("videos"),
                logger.clone(),
            )) {
                Ok(server) => {
                    app.manage(server);
                }
                Err(e) => logger.warn("APP", "无法启动视频播放服务", Some(&e.to_string())),
            }
            // 照原卷录入的原卷页面图（核对、插图）；启动失败只影响显示原卷
            match tauri::async_runtime::block_on(media_server::MediaServer::start(
                dirs.data.join("exams").join("sources"),
                logger.clone(),
            )) {
                Ok(server) => {
                    app.manage(media_server::ExamSourceServer(server));
                }
                Err(e) => logger.warn("APP", "无法启动原卷图片服务", Some(&e.to_string())),
            }

            // 立即显示窗口：启动画面写在 index.html 里，第一帧就能画出来（不设原生背景色：
            // 应用主题可以和系统不同，原生侧拿不到，设了反而让 macOS 标题栏颜色不对）
            let window = app.get_webview_window("main").unwrap();
            match main_window::fit_to_screen(&window) {
                Ok(Some((size, position))) => {
                    logger.debug("APP", &format!("主窗口 {size:?} 放在 {position:?}"), None)
                }
                Ok(None) => logger.warn("APP", "取不到屏幕信息，窗口按默认大小显示", None),
                Err(e) => logger.warn("APP", "无法按屏幕调整窗口大小", Some(&e.to_string())),
            }
            window.show().unwrap();

            // 打开并升级数据库：失败时不崩溃、不建新库，前端显示错误页（见 startup.rs）。
            // 完成前命令入口拒绝需要数据库的命令（startup::command_guard）
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let started = std::time::Instant::now();
                let state = handle.state::<startup::StartupState>();
                if let Some(failure) = early_failure {
                    state.fail(*failure);
                    return;
                }
                match startup::open_database(&dirs, &logger, |phase, detail| {
                    state.set_phase(phase, detail)
                })
                .await
                {
                    Ok(pool) => {
                        // 自适应复习：把今天到期的复习放进今天的日程，并清理过期未练的复习（失败不影响启动）
                        if let Err(e) = services::srs::finish_expired_periods(
                            &std::sync::Arc::new(pool.clone()),
                            std::sync::Arc::new(logger.clone()),
                        )
                        .await
                        {
                            logger.warn(
                                "SRS",
                                "启动时结束到期的标准计划失败",
                                Some(&e.to_string()),
                            );
                        }
                        if let Err(e) = services::srs::sync_all_today(&pool).await {
                            logger.warn("SRS", "启动时同步今日复习失败", Some(&e.to_string()));
                        }
                        // 「本次通过」口径变了：旧日程按新口径重算一次（只做一次）
                        services::practice::upgrade_pass_counts(&pool, &logger).await;
                        // 日志级别：设置页保存的（未设置为默认）
                        services::log_settings::LogSettingsService::apply_saved(&pool, &logger)
                            .await;
                        // AI 任务的等待上限、重试次数、后台同时进行的任务数（设置 → AI 任务）
                        let agent_settings = services::agent_settings::AgentSettingsService::new(
                            std::sync::Arc::new(pool.clone()),
                            std::sync::Arc::new(logger.clone()),
                        );
                        match agent_settings.apply_runtime().await {
                            Ok(settings) => handle
                                .state::<jobs::Jobs>()
                                .set_agent_slots(settings.job_slots as usize),
                            Err(e) => logger.warn(
                                "AGENT",
                                "读取 AI 任务设置失败，用默认值",
                                Some(&e.to_string()),
                            ),
                        }
                        // 局域网设备互传：设置里开启的话，就绪后启动服务（设置 → 附近的设备）
                        let lan = lan::LanNode::new(
                            pool.clone(),
                            logger.clone(),
                            dirs.data.clone(),
                            handle.package_info().version.to_string(),
                            lan_events(&handle),
                            handle.state::<jobs::Jobs>().inner().clone(),
                        );
                        handle.manage(lan.clone());
                        handle.manage(pool);
                        state.ready();
                        tauri::async_runtime::spawn(async move { lan.apply_saved().await });
                        logger.info(
                            "STARTUP",
                            &format!("数据已就绪（{:.1}s）", started.elapsed().as_secs_f64()),
                        );
                    }
                    Err(failure) => state.fail(*failure),
                }
            });

            Ok(())
        })
        .invoke_handler({
            let commands: fn(tauri::ipc::Invoke) -> bool = tauri::generate_handler![
                generate_word_explanation,
                ask_word_tutor,
                get_tutor_conversations,
                search_tutor_conversations,
                fork_tutor_conversation,
                get_tutor_activity,
                open_tutor_conversation,
                send_tutor_message,
                stop_tutor_conversation,
                set_tutor_queue,
                answer_tutor_question,
                get_dialogue_preparation,
                start_dialogue,
                open_dialogue,
                send_dialogue_message,
                stop_dialogue,
                add_dialogue_time,
                end_dialogue,
                close_dialogue,
                get_dialogues,
                rename_tutor_conversation,
                set_tutor_conversation_flags,
                delete_tutor_conversation,
                generate_word_examples,
                get_word_books,
                get_word_book_detail,
                get_word_book_statistics,
                get_tags,
                create_tag,
                set_material_tags,
                get_passage_word_cards,
                add_passage_target_word,
                remove_passage_target_word,
                suggest_passage_target_words,
                set_passage_target_words,
                update_passage_info,
                update_passage_translation,
                analyze_sentence,
                get_clip_guide,
                generate_clip_guide,
                start_word_cards,
                get_material_settings,
                save_material_settings,
                update_material_tags,
                rename_tag,
                delete_tag,
                get_word_materials,
                get_book_word_materials,
                get_material_linked_plans,
                get_global_word_book_statistics,
                create_word_book,
                update_word_book,
                delete_word_book,
                restore_word_book,
                get_word_book_practice,
                set_plan_words_known,
                set_plan_period,
                add_plan_word_sources,
                get_plan_material_candidates,
                preview_plan_materials,
                create_plan_from_materials,
                start_plan_question_sets,
                prepare_word_book_practice,
                get_words_by_book,
                add_word_to_book,
                update_word,
                delete_words,
                find_existing_words,
                get_study_plans,
                get_study_plan,
                update_study_plan_basic_info,
                generate_study_plan_schedule,
                start_study_plan_ordering,
                preview_study_plan,
                add_word_books_to_plan,
                create_study_plan_with_schedule,
                get_study_statistics,
                get_daily_learning_activity,
                get_learning_growth,
                get_badges,
                mark_badges_seen,
                get_growth_note,
                refresh_growth_note,
                // 学习计划状态管理命令
                start_study_plan,
                pause_study_plan,
                resume_study_plan,
                complete_study_plan,
                terminate_study_plan,
                restart_study_plan,
                publish_study_plan,
                delete_study_plan,
                get_plan_memory_overview,
                get_system_logs,
                get_log_level,
                set_log_level,
                get_lan_status,
                update_lan_settings,
                get_nearby_devices,
                refresh_nearby_devices,
                add_device_by_address,
                start_pairing,
                confirm_pairing,
                cancel_pairing,
                respond_pair_request,
                get_pending_pair_requests,
                get_paired_devices,
                unpair_device,
                start_lan_transfer,
                respond_transfer_offer,
                get_pending_transfer,
                write_client_log,
                open_log_folder,
                open_data_folder,
                open_microphone_settings,
                get_startup_status,
                check_for_update,
                install_update,
                restart_app,
                create_word_book_from_analysis,
                get_all_ai_providers,
                get_all_ai_models,
                set_default_ai_model,
                create_ai_provider,
                update_ai_provider,
                delete_ai_provider,
                create_ai_model,
                update_ai_model,
                delete_ai_model,
                test_ai_model,
                list_provider_remote_models,
                get_agent_catalog_providers,
                get_agent_catalog_models,
                // 批量分析相关命令
                extract_words_from_text,
                start_material_words,
                generate_words_from_intent,
                suggest_vocab_topics,
                start_word_analysis,
                analyze_word,
                // 新增的学习计划单词管理命令
                get_study_plan_words,
                get_study_plan_word_books,
                batch_remove_words_from_plan,
                get_study_plan_statistics,
                // 日历相关命令
                get_calendar_month_data,
                get_today_study_schedules,
                get_study_plan_calendar_data,
                #[cfg(debug_assertions)]
                diagnose_calendar_data,
                #[cfg(debug_assertions)]
                diagnose_study_plan_data,
                #[cfg(debug_assertions)]
                diagnose_today_schedules,
                // 数据管理相关命令
                get_database_statistics,
                reset_user_data,
                reset_selected_tables,
                delete_database_and_restart,
                // 单词拼读相关命令
                start_practice_session,
                submit_step_result,
                save_practice_progress,
                pause_practice_session,
                resume_practice_session,
                complete_practice_session,
                cancel_practice_session,
                get_incomplete_practice_sessions,
                get_practice_session_detail,
                get_plan_practice_sessions,
                get_study_plan_schedules,
                // TTS相关命令
                text_to_speech,
                get_tts_voices,
                get_default_tts_voice,
                clear_tts_cache,
                get_tts_cache_stats,
                get_agent_settings,
                update_agent_settings,
                get_prompt_profile,
                update_prompt_profile,
                apply_prompt_preset,
                preview_prompts,
                get_passage_word_candidates,
                get_plan_scope_counts,
                start_passage_planning,
                suggest_passage_scenes,
                start_passage_generation,
                get_passages,
                get_passage,
                get_passage_words,
                delete_passage,
                get_exam_prototypes,
                get_exam_source,
                resolve_exam_items,
                update_exam_group,
                update_exam_section,
                get_exams,
                get_exam,
                create_exam,
                update_exam_direction,
                update_exam_info,
                save_exam_outline,
                add_exam_question_set,
                update_exam_item,
                delete_exam_group,
                delete_exam,
                get_exam_paper,
                start_exam_attempt,
                save_exam_responses,
                submit_exam_attempt,
                regrade_exam_attempt,
                get_exam_attempt,
                get_exam_attempts,
                discard_exam_attempt,
                delete_exam_attempt,
                get_plan_exams,
                get_exam_plans,
                get_today_exam_tasks,
                add_exam_to_plan,
                remove_exam_from_plan,
                start_exam_planning,
                start_exam_generation,
                start_exam_analysis,
                start_exam_transcription,
                save_exam_recording,
                get_exam_recording,
                start_question_set_generation,
                get_question_set,
                rename_question_set,
                delete_question_set,
                start_passage_attempt,
                submit_passage_attempt,
                regrade_passage_open,
                get_passage_attempt,
                get_passage_statistics,
                get_practice_records,
                get_practice_stats,
                get_plan_passages,
                set_plan_passages,
                get_today_passage_tasks,
                get_plan_passage_candidates,
                complete_plan_passage_reading,
                read_material_file,
                prepare_passage_import,
                start_passage_import,
                start_material_import,
                get_passage_new_words,
                add_passage_words_to_book,
                get_tts_config,
                update_tts_config,
                get_tts_preferences,
                update_tts_preferences,
                list_jobs,
                cancel_job,
                remove_job,
                clear_finished_jobs,
                quit_app,
                set_quit_guard,
                get_setup_status,
                update_setup_record,
                connect_ai_service,
                connect_speech_service,
                get_local_tts_status,
                start_local_tts_download,
                delete_local_tts_model,
                get_pronunciation_status,
                update_pronunciation_settings,
                start_pronunciation_model_download,
                delete_pronunciation_model,
                assess_pronunciation,
                assess_shadowing,
                get_pronunciation_overview,
                get_dictation_status,
                start_dictation_model_download,
                delete_dictation_model,
                transcribe_speech,
                get_media_tools_status,
                set_ffmpeg_dir,
                start_video_import,
                find_video_subtitles,
                start_video_recognition,
                set_video_subtitles,
                get_speech_models,
                set_speech_model,
                start_speech_model_download,
                set_speech_source,
                test_speech_sources,
                import_speech_model,
                delete_speech_model,
                get_videos,
                get_video,
                get_video_peaks,
                rename_video,
                save_video_plan,
                create_video_plan,
                rename_video_plan,
                delete_video_plan,
                set_video_subtitle_offset,
                get_clips,
                suggest_video_requirements,
                start_video_plan,
                start_video_processing,
                get_passage_video,
                align_clip_sentences,
                start_video_reorganize,
                start_clip_refresh,
                delete_video,
                delete_video_source
            ];
            // 启动时数据库没打开：需要数据库的命令直接返回错误，不在取连接处崩溃（startup::command_guard）
            move |invoke: tauri::ipc::Invoke| {
                let app = invoke.message.webview().app_handle().clone();
                if let Some(error) = startup::command_guard(&app, invoke.message.command()) {
                    if let Some(logger) = app.try_state::<logger::Logger>() {
                        logger.warn(
                            "STARTUP",
                            &format!("数据库没打开，拒绝命令 {}", invoke.message.command()),
                            None,
                        );
                    }
                    invoke.resolver.reject(error);
                    return true;
                }
                commands(invoke)
            }
        })
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|app, event| {
            // macOS 从程序坞「退出」等系统发起的退出（code 为空；app.exit 发起的带 code，不拦）：
            // 窗口还在时同关窗一样拦一次（handlers/jobs.rs::intercept_quit）
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::ExitRequested {
                code: None, api, ..
            } = &event
            {
                if app.get_webview_window("main").is_some() && handlers::intercept_quit(app) {
                    api.prevent_exit();
                }
            }
            // 退出时告诉附近的设备本机下线（设备互传开启时）
            if let tauri::RunEvent::Exit = event {
                if let Some(lan) = app.try_state::<lan::LanNode>() {
                    lan.shutdown();
                }
            }
        });
}

/// 启动时记一行运行环境：系统与版本、芯片架构、程序位置（排查「系统版本太低」「打开的是旧安装包」这类问题）
async fn log_environment(logger: logger::Logger) {
    let version = os_version().await.unwrap_or_else(|| "版本未知".to_string());
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|e| format!("未知（{e}）"));
    logger.info(
        "APP",
        &format!(
            "运行环境：{} {version}，{}，程序位置 {exe}",
            std::env::consts::OS,
            std::env::consts::ARCH
        ),
    );
}

/// 系统版本：macOS 用 sw_vers（如「15.2（24C101）」），Windows 用 ver（如「10.0.26100.2605」）
async fn os_version() -> Option<String> {
    async fn run(program: &str, args: &[&str]) -> Option<String> {
        let output = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            process::command(program).args(args).output(),
        )
        .await
        .ok()?
        .ok()?;
        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        (!text.is_empty()).then_some(text)
    }
    if cfg!(target_os = "macos") {
        let version = run("sw_vers", &["-productVersion"]).await?;
        Some(match run("sw_vers", &["-buildVersion"]).await {
            Some(build) => format!("{version}（{build}）"),
            None => version,
        })
    } else if cfg!(target_os = "windows") {
        // 「Microsoft Windows [版本 10.0.26100.2605]」：取方括号里的版本号
        let text = run("cmd", &["/c", "ver"]).await?;
        Some(
            text.rsplit(' ')
                .next()
                .map(|v| v.trim_end_matches(']').to_string())
                .filter(|v| v.chars().next().is_some_and(|c| c.is_ascii_digit()))
                .unwrap_or(text),
        )
    } else {
        run("uname", &["-r"]).await
    }
}
