//! 视频库命令：视频组件（ffmpeg）状态与位置、导入（后台任务）、列表 / 详情 / 波形、改名、规划草稿、删除。见 services/video.rs。

use crate::error::{AppError, AppResult};
use crate::jobs::{JobLink, JobModule, JobSpec, Jobs, Lane};
use crate::logger::Logger;
use crate::media::{self, MediaTools, MediaToolsStatus};
use crate::repositories::settings_repository::SettingsRepository;
use crate::repositories::video_repository::VideoRepository;
use crate::services::{subtitle, video as video_service};
use crate::types::video::{
    SetVideoSubtitlesRequest, SpeechModels, StartVideoImportRequest, StartVideoPlanRequest,
    SubtitleDiscovery, Video, VideoDetail, VideoImportStarted, VideoPlan,
};
use sqlx::SqlitePool;
use std::path::Path;
use std::sync::Arc;
use tauri::{AppHandle, Manager};

/// 字幕文件上限（字幕是文本，正常不到 1MB）
const MAX_SUBTITLE_BYTES: u64 = 5 * 1024 * 1024;

/// 找 ffmpeg（设置里指定的目录优先）
pub(crate) async fn media_tools(app: &AppHandle) -> AppResult<Option<MediaTools>> {
    let pool = app.state::<SqlitePool>();
    let setting = SettingsRepository::get(pool.inner(), media::FFMPEG_DIR_SETTING).await?;
    Ok(media::locate(setting.as_deref()).await)
}

async fn require_tools(app: &AppHandle) -> AppResult<MediaTools> {
    media_tools(app).await?.ok_or_else(|| {
        AppError::ValidationError(
            "视频组件不可用，请重新安装应用，或在「设置 → 本机模型 → 视频组件」里选择 ffmpeg 所在的文件夹"
                .to_string(),
        )
    })
}

/// 视频组件状态
#[tauri::command]
pub async fn get_media_tools_status(app: AppHandle) -> AppResult<MediaToolsStatus> {
    let logger = app.state::<Logger>();
    logger.api_request("get_media_tools_status", None);
    let result = media_status(&app).await;
    super::finish(&logger, "get_media_tools_status", result)
}

async fn media_status(app: &AppHandle) -> AppResult<MediaToolsStatus> {
    let tools = media_tools(app).await?;
    Ok(MediaTools::status(tools.as_ref()).await)
}

/// 指定 ffmpeg 所在目录（None 表示恢复自动查找）；目录里没有可用的 ffmpeg 与 ffprobe 时拒绝
#[tauri::command]
pub async fn set_ffmpeg_dir(app: AppHandle, dir: Option<String>) -> AppResult<MediaToolsStatus> {
    let pool = app.state::<SqlitePool>();
    let logger = app.state::<Logger>();
    let dir = dir.map(|d| d.trim().to_string()).filter(|d| !d.is_empty());
    logger.api_request(
        "set_ffmpeg_dir",
        Some(&format!(
            "dir: {}",
            dir.as_deref().unwrap_or("（自动查找）")
        )),
    );
    let result = async {
        if let Some(dir) = &dir {
            if media::locate_in(Path::new(dir)).await.is_none() {
                return Err(AppError::ValidationError(
                    "这个文件夹里没有可用的 ffmpeg 和 ffprobe".to_string(),
                ));
            }
        }
        let mut conn = pool.acquire().await?;
        SettingsRepository::set(&mut conn, media::FFMPEG_DIR_SETTING, dir.as_deref()).await?;
        media_status(&app).await
    }
    .await;
    super::finish(&logger, "set_ffmpeg_dir", result)
}

/// 导入视频与字幕（后台任务）：字幕在这里就解析，格式不对立即报错；视频复制、转码、生成时间轴在任务里做
#[tauri::command]
pub async fn start_video_import(
    app: AppHandle,
    request: StartVideoImportRequest,
) -> AppResult<VideoImportStarted> {
    let pool = app.state::<SqlitePool>();
    let logger = app.state::<Logger>();
    logger.api_request(
        "start_video_import",
        Some(&format!("video: {}", request.video_path)),
    );
    let result = async {
        let tools = require_tools(&app).await?;
        let source = Path::new(&request.video_path).to_path_buf();
        let size = std::fs::metadata(&source)
            .map_err(|_| AppError::ValidationError("找不到这个视频文件".to_string()))?
            .len();
        // 没有字幕：导入后在本机识别（D61）
        let has_subtitle = !request.subtitle_path.trim().is_empty();
        if !has_subtitle && !request.recognize {
            return Err(AppError::ValidationError(
                "请选择字幕文件，或选择自动识别语音".to_string(),
            ));
        }
        let cues = if has_subtitle {
            read_cues(
                &request.subtitle_path,
                request.second_subtitle_path.as_deref(),
            )?
        } else {
            Vec::new()
        };

        let source_name = file_name(&source);
        let title = request
            .title
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| {
                source
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| source_name.clone())
            });
        let video_id = VideoRepository::insert(
            pool.inner(),
            &title,
            &source_name,
            has_subtitle
                .then(|| file_name(Path::new(&request.subtitle_path)))
                .as_deref(),
            &cues,
            size as i64,
        )
        .await?;

        let import = video_service::VideoImport {
            pool: Arc::new(pool.inner().clone()),
            logger: Arc::new(logger.inner().clone()),
            tools,
            data_dir: crate::app_paths::dirs(&app).data,
            video_id,
            source,
        };
        let job_id = app.state::<Jobs>().spawn(
            JobSpec {
                kind: "video_import",
                module: Some(JobModule::Videos),
                title: format!("导入视频 · {title}"),
                lane: Lane::Media,
                detached: true,
                link: Some(JobLink::new(
                    "video-editor",
                    serde_json::json!({ "videoId": video_id }),
                )),
            },
            move |ctx| import.run(ctx),
        );
        if has_subtitle {
            // 同时在 AI 队列里整理整部字幕（断句、补中文，与转码并行）；没配好 AI 时不影响导入，规划 / 切分前会再整理
            auto_translate(&app, video_id, &title).await;
        } else {
            // 识别排在导入之后（同一条 media 队列），识别完再整理
            spawn_recognize(&app, video_id, &title, false).await?;
        }
        Ok(VideoImportStarted { video_id, job_id })
    }
    .await;
    super::finish(&logger, "start_video_import", result)
}

/// 设置里打开了「导入时整理字幕」：在 AI 队列里整理整部字幕（断句、补中文）；没开始不影响导入，规划 / 切分前会再整理
async fn auto_translate(app: &AppHandle, video_id: i64, title: &str) {
    let pool = app.state::<SqlitePool>();
    let logger = app.state::<Logger>();
    match crate::services::material_settings::load(pool.inner()).await {
        Ok(settings) if !settings.video_auto_prepare => return,
        Err(e) => {
            logger.warn(
                "VIDEO",
                "读取素材设置失败，按默认整理字幕",
                Some(&e.to_string()),
            );
        }
        Ok(_) => {}
    }
    if let Err(e) = spawn_translate(app, video_id, title, None, false).await {
        logger.warn(
            "VIDEO",
            &format!("视频 {video_id} 没有开始翻译字幕"),
            Some(&e.to_string()),
        );
    }
}

/// 字幕文件（可带另一个语言的字幕）→ 字幕条
fn read_cues(path: &str, second: Option<&str>) -> AppResult<Vec<subtitle::Cue>> {
    let primary = read_subtitle(path)?;
    let secondary = second
        .filter(|p| !p.trim().is_empty())
        .map(read_subtitle)
        .transpose()?;
    subtitle::build_cues(&primary, secondary.as_deref())
}

/// 提交识别字幕的后台任务（media 队列：排在导入 / 转码之后）；识别完接着整理字幕
async fn spawn_recognize(
    app: &AppHandle,
    video_id: i64,
    title: &str,
    replace: bool,
) -> AppResult<String> {
    let job = crate::services::subtitle_recognition::RecognizeJob {
        pool: Arc::new(app.state::<SqlitePool>().inner().clone()),
        logger: Arc::new(app.state::<Logger>().inner().clone()),
        tools: require_tools(app).await?,
        data_dir: crate::app_paths::dirs(app).data,
        video_id,
        replace,
    };
    let app = app.clone();
    let title = title.to_string();
    Ok(app.clone().state::<Jobs>().spawn(
        JobSpec {
            kind: "video_recognize",
            module: Some(JobModule::Videos),
            title: format!("识别字幕 · {title}"),
            lane: Lane::Media,
            detached: true,
            link: Some(JobLink::new(
                "video-editor",
                serde_json::json!({ "videoId": video_id }),
            )),
        },
        move |ctx| async move {
            let count = job.run(&ctx).await?;
            auto_translate(&app, video_id, &title).await;
            Ok(serde_json::json!({ "videoId": video_id, "cues": count }))
        },
    ))
}

/// 选好视频后自动找字幕：视频旁边的同名字幕文件、视频自带的文字字幕（导出到缓存）
#[tauri::command]
pub async fn find_video_subtitles(
    app: AppHandle,
    video_path: String,
) -> AppResult<SubtitleDiscovery> {
    let logger = app.state::<Logger>();
    logger.api_request("find_video_subtitles", Some(&video_path));
    let result = async {
        let tools = require_tools(&app).await?;
        let path = Path::new(&video_path);
        if !path.is_file() {
            return Err(AppError::ValidationError("找不到这个视频文件".to_string()));
        }
        crate::services::subtitle_discovery::discover(
            &tools,
            path,
            &crate::app_paths::dirs(&app).cache,
            &logger,
        )
        .await
    }
    .await;
    super::finish(&logger, "find_video_subtitles", result)
}

/// 在本机识别字幕：还没有字幕的视频（导入时识别失败后重试），或 `replace` 时换掉已有的字幕（编辑器里的「重新识别」）
#[tauri::command]
pub async fn start_video_recognition(
    app: AppHandle,
    video_id: i64,
    replace: bool,
) -> AppResult<String> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "start_video_recognition",
        Some(&format!("{video_id} replace={replace}")),
    );
    let result = async {
        let video = VideoRepository::get(app.state::<SqlitePool>().inner(), video_id)
            .await?
            .ok_or_else(|| AppError::NotFound("视频不存在".to_string()))?;
        if video.cue_count > 0 && !replace {
            return Err(AppError::ValidationError(
                "这个视频已经有字幕了".to_string(),
            ));
        }
        check_subtitle_free(&app, video_id)?;
        spawn_recognize(&app, video_id, &video.title, replace).await
    }
    .await;
    super::finish(&logger, "start_video_recognition", result)
}

/// 现在能不能换这个视频的字幕：正在识别、整理（逐条写回）、规划、切分时不能换
fn check_subtitle_free(app: &AppHandle, video_id: i64) -> AppResult<()> {
    let reason = if running(app, video_id, &["video_recognize"]) {
        Some("正在识别字幕，可以先停止识别")
    } else if running(app, video_id, &["video_translate"]) {
        Some("字幕正在整理（断句、翻译），整理完再换")
    } else if running(
        app,
        video_id,
        &[
            "video_import",
            "video_plan",
            "video_process",
            "video_refresh",
        ],
    ) {
        Some("这个视频正在导入、规划、生成或更新场景片段，完成后再换")
    } else {
        None
    };
    match reason {
        Some(text) => Err(AppError::ValidationError(text.to_string())),
        None => Ok(()),
    }
}

/// 用字幕文件补上字幕（还没有字幕的视频），或 `replace` 时换掉已有的字幕；已规划的片段只记时间范围，不受影响
#[tauri::command]
pub async fn set_video_subtitles(
    app: AppHandle,
    request: SetVideoSubtitlesRequest,
) -> AppResult<()> {
    let pool = app.state::<SqlitePool>();
    let logger = app.state::<Logger>();
    logger.api_request("set_video_subtitles", Some(&format!("{:?}", request)));
    let result = async {
        let video = VideoRepository::get(pool.inner(), request.video_id)
            .await?
            .ok_or_else(|| AppError::NotFound("视频不存在".to_string()))?;
        if video.cue_count > 0 && !request.replace {
            return Err(AppError::ValidationError(
                "这个视频已经有字幕了".to_string(),
            ));
        }
        check_subtitle_free(&app, request.video_id)?;
        let cues = read_cues(
            &request.subtitle_path,
            request.second_subtitle_path.as_deref(),
        )?;
        VideoRepository::set_subtitles(
            pool.inner(),
            request.video_id,
            &file_name(Path::new(&request.subtitle_path)),
            &cues,
        )
        .await?;
        auto_translate(&app, request.video_id, &video.title).await;
        Ok(())
    }
    .await;
    super::finish(&logger, "set_video_subtitles", result)
}

/// 语音识别模型：可选的几个、各自下载了没有、选用的是哪个（设置页）
#[tauri::command]
pub async fn get_speech_models(app: AppHandle) -> AppResult<SpeechModels> {
    let logger = app.state::<Logger>();
    logger.api_request("get_speech_models", None);
    let pool = app.state::<SqlitePool>();
    let selected = crate::services::subtitle_recognition::selected_model(pool.inner()).await;
    let source = crate::services::subtitle_recognition::selected_source(pool.inner()).await;
    let result = Ok(crate::services::subtitle_recognition::models_status(
        &crate::app_paths::dirs(&app).data,
        selected,
        &source,
    ));
    super::finish(&logger, "get_speech_models", result)
}

/// 选用哪个识别模型（之后的识别用它；没下载的识别时再下载）
#[tauri::command]
pub async fn set_speech_model(app: AppHandle, model_id: String) -> AppResult<()> {
    let logger = app.state::<Logger>();
    logger.api_request("set_speech_model", Some(&model_id));
    let result = crate::services::subtitle_recognition::select_model(
        app.state::<SqlitePool>().inner(),
        &model_id,
    )
    .await;
    super::finish(&logger, "set_speech_model", result)
}

/// 下载识别模型（后台任务，可取消；断了下次接着下）
#[tauri::command]
pub async fn start_speech_model_download(app: AppHandle, model_id: String) -> AppResult<String> {
    let logger = app.state::<Logger>();
    logger.api_request("start_speech_model_download", Some(&model_id));
    let result = async {
        let model = crate::services::subtitle_recognition::find_model(&model_id)?;
        if model_in_use(&app) {
            return Err(AppError::ValidationError(
                "正在识别字幕或下载模型，完成后再试".to_string(),
            ));
        }
        let data_dir = crate::app_paths::dirs(&app).data;
        let source = crate::services::subtitle_recognition::selected_source(
            app.state::<SqlitePool>().inner(),
        )
        .await;
        let task_logger = Arc::new(logger.inner().clone());
        Ok(app.state::<Jobs>().spawn(
            JobSpec {
                kind: "speech_model_download",
                module: Some(JobModule::Videos),
                title: format!("下载识别模型 · {}", model.label),
                lane: Lane::Download,
                detached: true,
                link: None,
            },
            move |ctx| async move {
                ctx.stage(format!("下载识别模型（{}）", model.label));
                ctx.detail(serde_json::json!({ "modelId": model.id }));
                crate::services::subtitle_recognition::ensure_model(
                    &data_dir,
                    model,
                    &source,
                    &task_logger,
                    |f| ctx.progress((f * 100.0) as u64, 100),
                    || ctx.is_cancelled(),
                )
                .await?;
                Ok(serde_json::json!({ "modelId": model.id }))
            },
        ))
    }
    .await;
    super::finish(&logger, "start_speech_model_download", result)
}

/// 选用哪个下载来源：auto（按顺序试）或某个来源
#[tauri::command]
pub async fn set_speech_source(app: AppHandle, source_id: String) -> AppResult<()> {
    let logger = app.state::<Logger>();
    logger.api_request("set_speech_source", Some(&source_id));
    let result = crate::services::subtitle_recognition::select_source(
        app.state::<SqlitePool>().inner(),
        &source_id,
    )
    .await;
    super::finish(&logger, "set_speech_source", result)
}

/// 测试各下载来源能不能连上、速度多快（同时测）
#[tauri::command]
pub async fn test_speech_sources(
    app: AppHandle,
) -> AppResult<Vec<crate::types::video::SpeechSourceTest>> {
    let logger = app.state::<Logger>();
    logger.api_request("test_speech_sources", None);
    let tests = crate::services::subtitle_recognition::SOURCES
        .iter()
        .map(crate::services::subtitle_recognition::test_source);
    let result = Ok(futures::future::join_all(tests).await);
    if let Ok(list) = &result {
        logger.info(
            "VIDEO",
            &format!(
                "测试模型下载来源：{}",
                list.iter()
                    .map(|t| format!(
                        "{} {}",
                        t.id,
                        if t.ok {
                            format!("{} KB/s", t.bytes_per_second / 1024)
                        } else {
                            t.error.clone().unwrap_or_default()
                        }
                    ))
                    .collect::<Vec<_>>()
                    .join("；")
            ),
        );
    }
    super::finish(&logger, "test_speech_sources", result)
}

/// 从文件导入识别模型（在别处下好的；校验大小与 sha256）
#[tauri::command]
pub async fn import_speech_model(
    app: AppHandle,
    model_id: String,
    file_path: String,
) -> AppResult<()> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "import_speech_model",
        Some(&format!("{model_id}: {file_path}")),
    );
    let result = async {
        let model = crate::services::subtitle_recognition::find_model(&model_id)?;
        if model_in_use(&app) {
            return Err(AppError::ValidationError(
                "正在识别字幕或下载模型，完成后再导入".to_string(),
            ));
        }
        let data_dir = crate::app_paths::dirs(&app).data;
        tokio::task::spawn_blocking(move || {
            crate::services::subtitle_recognition::import_model_file(
                &data_dir,
                model,
                Path::new(&file_path),
            )
        })
        .await
        .map_err(|e| AppError::InternalError(format!("导入模型失败：{e}")))?
    }
    .await;
    super::finish(&logger, "import_speech_model", result)
}

/// 正在识别字幕或下载模型（这时不能删、不能再下载）
fn model_in_use(app: &AppHandle) -> bool {
    app.state::<Jobs>().list().into_iter().any(|j| {
        matches!(j.kind.as_str(), "video_recognize" | "speech_model_download")
            && j.status.is_active()
    })
}

/// 删除下载的识别模型（下次识别时再下载）
#[tauri::command]
pub async fn delete_speech_model(app: AppHandle, model_id: String) -> AppResult<()> {
    let logger = app.state::<Logger>();
    logger.api_request("delete_speech_model", Some(&model_id));
    let result = async {
        let model = crate::services::subtitle_recognition::find_model(&model_id)?;
        if model_in_use(&app) {
            return Err(AppError::ValidationError(
                "正在识别字幕或下载模型，完成后再删除".to_string(),
            ));
        }
        crate::services::subtitle_recognition::delete_model(
            &crate::app_paths::dirs(&app).data,
            model,
        )
    }
    .await;
    super::finish(&logger, "delete_speech_model", result)
}

fn read_subtitle(path: &str) -> AppResult<String> {
    let meta = std::fs::metadata(path)
        .map_err(|_| AppError::ValidationError("找不到字幕文件".to_string()))?;
    if meta.len() > MAX_SUBTITLE_BYTES {
        return Err(AppError::ValidationError(
            "字幕文件太大，不像是字幕".to_string(),
        ));
    }
    let bytes =
        std::fs::read(path).map_err(|e| AppError::InternalError(format!("读取字幕失败：{e}")))?;
    Ok(crate::services::passage_import::decode_text(&bytes))
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// 文件路径 → 本机媒体服务的地址（服务没启动时为 None）
pub(crate) fn url_of(app: &AppHandle) -> impl Fn(&Path) -> Option<String> {
    let server = app
        .try_state::<crate::media_server::MediaServer>()
        .map(|s| s.inner().clone());
    move |path| server.as_ref().and_then(|s| s.url(path))
}

#[tauri::command]
pub async fn get_videos(app: AppHandle) -> AppResult<Vec<Video>> {
    let pool = app.state::<SqlitePool>();
    let logger = app.state::<Logger>();
    logger.api_request("get_videos", None);
    let data = crate::app_paths::dirs(&app).data;
    let result = async {
        let rows = VideoRepository::list(pool.inner()).await?;
        let missing = video_service::missing_covers(&rows, &data);
        if !missing.is_empty() {
            if let Some(tools) = media_tools(&app).await? {
                video_service::backfill_covers(tools, missing, Arc::new(logger.inner().clone()));
            }
        }
        let mut tags =
            crate::repositories::tag_repository::TagRepository::new(Arc::new(pool.inner().clone()))
                .tags_of_kind(crate::types::material::MaterialKind::Video)
                .await?;
        Ok(rows
            .iter()
            .map(|row| Video {
                tags: tags.remove(&row.id).unwrap_or_default(),
                ..video_service::to_video(row, &data, &url_of(&app))
            })
            .collect())
    }
    .await;
    super::finish(&logger, "get_videos", result)
}

#[tauri::command]
pub async fn get_video(app: AppHandle, video_id: i64) -> AppResult<VideoDetail> {
    let pool = app.state::<SqlitePool>();
    let logger = app.state::<Logger>();
    logger.api_request("get_video", Some(&format!("video_id: {video_id}")));
    let result = async {
        let row = VideoRepository::get(pool.inner(), video_id)
            .await?
            .ok_or_else(|| AppError::NotFound("视频不存在，可能已被删除".to_string()))?;
        let clips = VideoRepository::clips(pool.inner(), video_id).await?;
        let data = crate::app_paths::dirs(&app).data;
        // 短文库里删掉的短片只删了记录：顺手清掉没有记录的短片文件（处理中时不清，文件可能还没登记）
        if !busy(&app, video_id) {
            video_service::prune_clip_files(&data, video_id, &clips, &logger);
        }
        // 至少有一个规划（新导入的视频、或规划都删掉了）
        let mut plans = VideoRepository::plans(pool.inner(), video_id).await?;
        if plans.is_empty() {
            VideoRepository::insert_plan(pool.inner(), video_id, "规划 1", &VideoPlan::default())
                .await?;
            plans = VideoRepository::plans(pool.inner(), video_id).await?;
        }
        let outdated =
            crate::services::video_processing::outdated_clips(pool.inner(), &row, &clips).await?;
        Ok(video_service::to_detail(
            &row,
            &plans,
            &data,
            &clips,
            &outdated,
            &url_of(&app),
        ))
    }
    .await;
    super::finish(&logger, "get_video", result)
}

/// 波形峰值（每秒 50 个，0–1）
#[tauri::command]
pub async fn get_video_peaks(app: AppHandle, video_id: i64) -> AppResult<Vec<f32>> {
    let logger = app.state::<Logger>();
    logger.api_request("get_video_peaks", Some(&format!("video_id: {video_id}")));
    let peaks = video_service::read_peaks(&crate::app_paths::dirs(&app).data, video_id);
    super::finish(&logger, "get_video_peaks", Ok(peaks))
}

#[tauri::command]
pub async fn rename_video(app: AppHandle, video_id: i64, title: String) -> AppResult<()> {
    let logger = app.state::<Logger>();
    logger.api_request("rename_video", Some(&format!("video_id: {video_id}")));
    let result = async {
        let title = title.trim();
        if title.is_empty() || title.chars().count() > 100 {
            return Err(AppError::ValidationError("标题需要 1–100 个字".to_string()));
        }
        let pool = app.state::<SqlitePool>();
        if VideoRepository::rename(pool.inner(), video_id, title).await? {
            Ok(())
        } else {
            Err(AppError::NotFound("视频不存在，可能已被删除".to_string()))
        }
    }
    .await;
    super::finish(&logger, "rename_video", result)
}

/// 保存切分规划草稿（编辑器自动保存）
#[tauri::command]
pub async fn save_video_plan(app: AppHandle, plan_id: i64, plan: VideoPlan) -> AppResult<()> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "save_video_plan",
        Some(&format!(
            "plan_id: {plan_id}, segments: {}",
            plan.segments.len()
        )),
    );
    let pool = app.state::<SqlitePool>();
    let result = async {
        let row = plan_row(&app, plan_id).await?;
        // AI 规划 / 切分进行中不能改规划：任务结束时会写入或按规划切分，中途改动会被覆盖或切出不一致的片段
        if busy(&app, row.video_id) {
            return Err(AppError::ValidationError(
                "这个视频正在处理，等它完成后再修改".to_string(),
            ));
        }
        VideoRepository::save_plan(pool.inner(), plan_id, &plan).await?;
        Ok(())
    }
    .await;
    super::finish(&logger, "save_video_plan", result)
}

async fn plan_row(
    app: &AppHandle,
    plan_id: i64,
) -> AppResult<crate::repositories::video_repository::PlanRow> {
    VideoRepository::get_plan(app.state::<SqlitePool>().inner(), plan_id)
        .await?
        .ok_or_else(|| AppError::NotFound("这个规划不存在，可能已被删除".to_string()))
}

fn plan_info(
    row: &crate::repositories::video_repository::PlanRow,
) -> crate::types::video::VideoPlanInfo {
    crate::types::video::VideoPlanInfo {
        id: row.id,
        name: row.name.clone(),
        plan: row.plan(),
        created_at: row.created_at.clone(),
        updated_at: row.updated_at.clone(),
    }
}

/// 新建规划：空白，或复制一个已有规划（copy_from）；名字为空时用「规划 N」
#[tauri::command]
pub async fn create_video_plan(
    app: AppHandle,
    video_id: i64,
    name: Option<String>,
    copy_from: Option<i64>,
) -> AppResult<crate::types::video::VideoPlanInfo> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "create_video_plan",
        Some(&format!("video_id: {video_id}, copy_from: {copy_from:?}")),
    );
    let pool = app.state::<SqlitePool>();
    let result = async {
        let existing = VideoRepository::plans(pool.inner(), video_id).await?;
        let plan = match copy_from {
            Some(id) => {
                let source = plan_row(&app, id).await?;
                if source.video_id != video_id {
                    return Err(AppError::ValidationError(
                        "只能复制这个视频的规划".to_string(),
                    ));
                }
                source.plan()
            }
            None => VideoPlan::default(),
        };
        let name = name
            .map(|n| n.trim().chars().take(30).collect::<String>())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| format!("规划 {}", existing.len() + 1));
        let id = VideoRepository::insert_plan(pool.inner(), video_id, &name, &plan).await?;
        Ok(plan_info(&plan_row(&app, id).await?))
    }
    .await;
    super::finish(&logger, "create_video_plan", result)
}

/// 规划改名（1–30 个字）
#[tauri::command]
pub async fn rename_video_plan(app: AppHandle, plan_id: i64, name: String) -> AppResult<()> {
    let logger = app.state::<Logger>();
    logger.api_request("rename_video_plan", Some(&format!("plan_id: {plan_id}")));
    let result = async {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 30 {
            return Err(AppError::ValidationError(
                "规划名称需要 1–30 个字".to_string(),
            ));
        }
        if VideoRepository::rename_plan(app.state::<SqlitePool>().inner(), plan_id, name).await? {
            Ok(())
        } else {
            Err(AppError::NotFound(
                "这个规划不存在，可能已被删除".to_string(),
            ))
        }
    }
    .await;
    super::finish(&logger, "rename_video_plan", result)
}

/// 删除规划：已经切出的片段保留（它们是素材）；处理中不能删
#[tauri::command]
pub async fn delete_video_plan(app: AppHandle, plan_id: i64) -> AppResult<()> {
    let logger = app.state::<Logger>();
    logger.api_request("delete_video_plan", Some(&format!("plan_id: {plan_id}")));
    let result = async {
        let row = plan_row(&app, plan_id).await?;
        if busy(&app, row.video_id) {
            return Err(AppError::ValidationError(
                "这个视频正在处理，等它完成后再删除规划".to_string(),
            ));
        }
        VideoRepository::delete_plan(app.state::<SqlitePool>().inner(), plan_id).await?;
        logger.info(
            "VIDEO",
            &format!("删除了视频 {} 的规划「{}」", row.video_id, row.name),
        );
        Ok(())
    }
    .await;
    super::finish(&logger, "delete_video_plan", result)
}

/// AI 规划切分（后台任务）：结果直接写进规划草稿，编辑器在任务结束时重新读取（可撤销）
#[tauri::command]
pub async fn start_video_plan(app: AppHandle, request: StartVideoPlanRequest) -> AppResult<String> {
    let pool = app.state::<SqlitePool>();
    let logger = app.state::<Logger>();
    logger.api_request(
        "start_video_plan",
        Some(&format!(
            "video_id: {}, {}–{}s, feedback: {}",
            request.video_id,
            request.min_seconds,
            request.max_seconds,
            request.feedback.is_some()
        )),
    );
    let result = async {
        if !(5..=900).contains(&request.min_seconds)
            || !(5..=900).contains(&request.max_seconds)
            || request.min_seconds > request.max_seconds
        {
            return Err(AppError::ValidationError(
                "每段时长需在 5–900 秒之间，最多不能小于最少".to_string(),
            ));
        }
        if request.requirements.chars().count() > 500
            || request
                .feedback
                .as_deref()
                .is_some_and(|f| f.chars().count() > 500)
        {
            return Err(AppError::ValidationError(
                "要求和意见各不超过 500 字".to_string(),
            ));
        }
        if busy(&app, request.video_id) {
            return Err(AppError::ValidationError(
                "这个视频正在处理，等它完成后再规划".to_string(),
            ));
        }
        recognizing_check(&app, request.video_id)?;
        let row = VideoRepository::get(pool.inner(), request.video_id)
            .await?
            .ok_or_else(|| AppError::NotFound("视频不存在，可能已被删除".to_string()))?;
        if row.status != "ready" && row.status != "done" {
            return Err(AppError::ValidationError("视频还没有导入完成".to_string()));
        }
        if plan_row(&app, request.plan_id).await?.video_id != request.video_id {
            return Err(AppError::ValidationError("规划不属于这个视频".to_string()));
        }
        let pool_arc = Arc::new(pool.inner().clone());
        let pool_arc_for_tags = pool_arc.clone();
        let logger_arc = Arc::new(logger.inner().clone());
        let job = crate::services::video_plan::VideoPlanJob {
            model: crate::services::agent_settings::AgentSettingsService::new(
                pool_arc.clone(),
                logger_arc.clone(),
            )
            .model_for(crate::services::agent_settings::AgentTaskKind::Video, None)
            .await?,
            profile: crate::services::prompt_profile::PromptProfileService::load(pool.inner())
                .await?,
            paths: super::agent_paths(&app)?,
            pool: pool_arc,
            logger: logger_arc,
            video_id: request.video_id,
            requirements: request.requirements.trim().to_string(),
            min_seconds: request.min_seconds,
            max_seconds: request.max_seconds,
            feedback: request.feedback.clone(),
            plan_id: request.plan_id,
            tags: crate::services::tag::TagService::new(pool_arc_for_tags)
                .known_names()
                .await?,
        };
        let id = app.state::<Jobs>().spawn(
            JobSpec {
                kind: "video_plan",
                module: Some(JobModule::Videos),
                title: format!("规划切分 · {}", row.title),
                lane: Lane::Agent,
                detached: true,
                link: Some(JobLink::new(
                    "video-editor",
                    serde_json::json!({ "videoId": request.video_id, "planId": request.plan_id }),
                )),
            },
            move |ctx| job.run(ctx),
        );
        // 字幕还没整理完（导入时的整理没做完）：另起后台任务接着整理，规划不等它（先提交规划，空闲名额先给规划）。
        // 「设置 → 素材与计划 → 导入时整理字幕」关掉时不自动整理（切分前仍会补上没整理的字幕）
        let auto_prepare = crate::services::material_settings::load(pool.inner())
            .await
            .map(|s| s.video_auto_prepare)
            .unwrap_or(true);
        if auto_prepare
            && crate::services::video_translate::needs_prepare(&row.cues())
            && !running(
                &app,
                request.video_id,
                &["video_translate", "video_recognize"],
            )
        {
            if let Err(e) = spawn_translate(&app, request.video_id, &row.title, None, false).await {
                logger.warn(
                    "VIDEO",
                    &format!("视频 {} 没有开始整理字幕", request.video_id),
                    Some(&e.to_string()),
                );
            }
        }
        Ok(id)
    }
    .await;
    super::finish(&logger, "start_video_plan", result)
}

/// 按规划切出短片并生成短文（后台任务，media 队列）；已切好的片段跳过，可以中途停止后继续
#[tauri::command]
pub async fn start_video_processing(app: AppHandle, plan_id: i64) -> AppResult<String> {
    let pool = app.state::<SqlitePool>();
    let logger = app.state::<Logger>();
    logger.api_request(
        "start_video_processing",
        Some(&format!("plan_id: {plan_id}")),
    );
    let result = async {
        let plan = plan_row(&app, plan_id).await?;
        let video_id = plan.video_id;
        if busy(&app, video_id) {
            return Err(AppError::ValidationError(
                "这个视频已经有任务在进行".to_string(),
            ));
        }
        recognizing_check(&app, video_id)?;
        let row = VideoRepository::get(pool.inner(), video_id)
            .await?
            .ok_or_else(|| AppError::NotFound("视频不存在，可能已被删除".to_string()))?;
        if plan.plan().segments.is_empty() {
            return Err(AppError::ValidationError(
                "还没有片段，先规划切分".to_string(),
            ));
        }
        let pool_arc = Arc::new(pool.inner().clone());
        let logger_arc = Arc::new(logger.inner().clone());
        let job = crate::services::video_processing::VideoProcessJob {
            tools: require_tools(&app).await?,
            model: crate::services::agent_settings::AgentSettingsService::new(
                pool_arc.clone(),
                logger_arc.clone(),
            )
            .model_for(crate::services::agent_settings::AgentTaskKind::Video, None)
            .await?,
            profile: crate::services::prompt_profile::PromptProfileService::load(pool.inner())
                .await?,
            paths: super::agent_paths(&app)?,
            data_dir: crate::app_paths::dirs(&app).data,
            pool: pool_arc,
            logger: logger_arc,
            video_id,
            wait_for: running_ids(&app, video_id, &["video_translate"]),
            plan_id,
        };
        let title = row.title.clone();
        let app2 = app.clone();
        Ok(app.state::<Jobs>().spawn(
            JobSpec {
                kind: "video_process",
                module: Some(JobModule::Videos),
                title: format!("切分视频 · {}", row.title),
                lane: Lane::Media,
                detached: true,
                link: Some(JobLink::new(
                    "video-editor",
                    serde_json::json!({ "videoId": video_id, "planId": plan_id }),
                )),
            },
            move |ctx| async move {
                let cancelled = ctx.clone();
                let result = job.run(ctx).await;
                // 片段存好这个任务就结束，片段里词汇的单词卡另起任务生成，不挡编辑器
                if let Ok(value) = &result {
                    if !cancelled.is_cancelled() {
                        spawn_clip_word_cards(&app2, video_id, plan_id, &title, value).await;
                    }
                }
                result
            },
        ))
    }
    .await;
    super::finish(&logger, "start_video_processing", result)
}

/// 给刚切出的片段里还没有单词卡的词汇（不在词汇本里的）生成单词卡（后台任务）。
/// 没有要生成的、取不到模型时不提交；失败只记警告（打开片段时还会按需补）
async fn spawn_clip_word_cards(
    app: &AppHandle,
    video_id: i64,
    plan_id: i64,
    title: &str,
    result: &serde_json::Value,
) {
    let ids: Vec<i64> = result
        .get("passageIds")
        .and_then(serde_json::Value::as_array)
        .map(|a| a.iter().filter_map(serde_json::Value::as_i64).collect())
        .unwrap_or_default();
    if ids.is_empty() {
        return;
    }
    let pool = Arc::new(app.state::<SqlitePool>().inner().clone());
    let logger = Arc::new(app.state::<Logger>().inner().clone());
    let prepared = async {
        let (words, meanings) =
            crate::services::word_cards::WordCardService::new(pool.clone(), logger.clone())
                .missing_for(&ids)
                .await?;
        if words.is_empty() {
            return Ok(None);
        }
        let settings = crate::services::agent_settings::AgentSettingsService::new(
            pool.clone(),
            logger.clone(),
        );
        let model = settings
            .model_for(
                crate::services::agent_settings::AgentTaskKind::Phonics,
                None,
            )
            .await?;
        let batch_size = settings.get().await?.batch_size.max(1) as usize;
        let profile = crate::services::prompt_profile::PromptProfileService::load(&pool).await?;
        AppResult::Ok(Some(crate::services::video_processing::ClipWordCardsJob {
            pool: pool.clone(),
            logger: logger.clone(),
            data_dir: crate::app_paths::dirs(app).data,
            model,
            profile,
            batch_size,
            title: title.to_string(),
            words,
            meanings,
        }))
    }
    .await;
    match prepared {
        Ok(Some(job)) => {
            let covered: Vec<String> = job.words.iter().map(|w| w.to_lowercase()).collect();
            app.state::<Jobs>().spawn(
                JobSpec {
                    kind: "word_cards",
                    module: Some(JobModule::Videos),
                    title: format!("生成单词卡 · {title}"),
                    lane: Lane::Agent,
                    detached: true,
                    // passageIds：打开其中的片段时认出这个任务；words：它负责哪些词（后加的词另起任务）
                    link: Some(JobLink::new(
                        "video-editor",
                        serde_json::json!({ "videoId": video_id, "planId": plan_id, "passageIds": ids, "words": covered }),
                    )),
                },
                move |ctx| job.run(ctx),
            );
        }
        Ok(None) => {}
        Err(e) => logger.warn(
            "VIDEO",
            "切分后没能开始生成单词卡（打开片段时会再补）",
            Some(&e.to_string()),
        ),
    }
}

/// 重新整理字幕：去掉断句判断（英文与已有的中文保留），AI 按现在的规则对整部重新断句、补上缺的中文（后台任务）
#[tauri::command]
pub async fn start_video_reorganize(app: AppHandle, video_id: i64) -> AppResult<String> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "start_video_reorganize",
        Some(&format!("video_id: {video_id}")),
    );
    let result = async {
        let pool = app.state::<SqlitePool>();
        let row = VideoRepository::get(pool.inner(), video_id)
            .await?
            .ok_or_else(|| AppError::NotFound("视频不存在，可能已被删除".to_string()))?;
        if row.cues().is_empty() {
            return Err(AppError::ValidationError("这个视频还没有字幕".to_string()));
        }
        check_subtitle_free(&app, video_id)?;
        super::ensure_ai(&app, crate::services::agent_settings::AgentTaskKind::Video).await?;
        spawn_translate(&app, video_id, &row.title, None, true).await
    }
    .await;
    super::finish(&logger, "start_video_reorganize", result)
}

/// 按现在的字幕更新句子跟不上的场景片段（后台任务）；字幕还在整理时先等它做完
#[tauri::command]
pub async fn start_clip_refresh(app: AppHandle, video_id: i64) -> AppResult<String> {
    let logger = app.state::<Logger>();
    logger.api_request("start_clip_refresh", Some(&format!("video_id: {video_id}")));
    let result = async {
        let pool = app.state::<SqlitePool>();
        let row = VideoRepository::get(pool.inner(), video_id)
            .await?
            .ok_or_else(|| AppError::NotFound("视频不存在，可能已被删除".to_string()))?;
        if running(&app, video_id, &["video_recognize"]) {
            return Err(AppError::ValidationError(
                "正在识别字幕，识别完再更新".to_string(),
            ));
        }
        if busy(&app, video_id) {
            return Err(AppError::ValidationError(
                "这个视频正在导入、规划、生成或更新场景片段，完成后再更新".to_string(),
            ));
        }
        let pool_arc = Arc::new(pool.inner().clone());
        let logger_arc = Arc::new(logger.inner().clone());
        let job = crate::services::video_processing::ClipRefreshJob {
            model: crate::services::agent_settings::AgentSettingsService::new(
                pool_arc.clone(),
                logger_arc.clone(),
            )
            .model_for(crate::services::agent_settings::AgentTaskKind::Video, None)
            .await?,
            profile: crate::services::prompt_profile::PromptProfileService::load(pool.inner())
                .await?,
            paths: super::agent_paths(&app)?,
            pool: pool_arc,
            logger: logger_arc,
            video_id,
            wait_for: running_ids(&app, video_id, &["video_translate"]),
        };
        Ok(app.state::<Jobs>().spawn(
            JobSpec {
                kind: "video_refresh",
                module: Some(JobModule::Videos),
                title: format!("更新场景片段 · {}", row.title),
                lane: Lane::Agent,
                detached: true,
                link: Some(JobLink::new(
                    "video-editor",
                    serde_json::json!({ "videoId": video_id }),
                )),
            },
            move |ctx| job.run(ctx),
        ))
    }
    .await;
    super::finish(&logger, "start_clip_refresh", result)
}

/// 短文对应的视频短片；不是视频短片时返回 null
#[tauri::command]
pub async fn get_passage_video(
    app: AppHandle,
    passage_id: i64,
) -> AppResult<Option<crate::types::video::PassageVideo>> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "get_passage_video",
        Some(&format!("passage_id: {passage_id}")),
    );
    let result = passage_video(&app, passage_id).await;
    super::finish(&logger, "get_passage_video", result)
}

/// 场景片段每句台词真正说出来的起止（单句播放按它切）；发音评估模型没下载等情况返回 null，界面照用字幕时间
#[tauri::command]
pub async fn align_clip_sentences(
    app: AppHandle,
    passage_id: i64,
) -> AppResult<Option<Vec<Option<crate::services::clip_alignment::SentenceSpan>>>> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "align_clip_sentences",
        Some(&format!("passage_id: {passage_id}")),
    );
    let result = async {
        let pool = app.state::<SqlitePool>();
        let dirs = crate::app_paths::dirs(&app);
        crate::services::clip_alignment::align(
            Arc::new(pool.inner().clone()),
            Arc::new(logger.inner().clone()),
            media_tools(&app).await?,
            &dirs.data,
            &dirs.cache,
            passage_id,
        )
        .await
    }
    .await;
    super::finish(&logger, "align_clip_sentences", result)
}

async fn passage_video(
    app: &AppHandle,
    passage_id: i64,
) -> AppResult<Option<crate::types::video::PassageVideo>> {
    let pool = app.state::<SqlitePool>();
    let Some(clip) = VideoRepository::clip_of_passage(pool.inner(), passage_id).await? else {
        return Ok(None);
    };
    let title = VideoRepository::get(pool.inner(), clip.video_id)
        .await?
        .map(|v| v.title)
        .unwrap_or_default();
    let data = crate::app_paths::dirs(app).data;
    let url = url_of(app);
    let path = |file: &str| {
        url(&crate::services::video_processing::clip_path(
            &data,
            clip.video_id,
            file,
        ))
    };
    Ok(Some(crate::types::video::PassageVideo {
        video_id: clip.video_id,
        video_title: title,
        clip_url: path(&clip.file).ok_or_else(|| {
            AppError::NotFound("场景片段的视频文件不见了，可能已被删除".to_string())
        })?,
        poster_url: clip.poster_file.as_deref().and_then(path),
        start_ms: clip.start_ms,
        end_ms: clip.end_ms,
    }))
}

/// 「AI 规划切分」里的要求建议：AI 读字幕给 4–6 条贴合这个视频的切分要求；存进规划草稿，下次直接用
/// （refresh 换一批，`exclude` 是已经给过的建议，新的一批不重复）
#[tauri::command]
pub async fn suggest_video_requirements(
    app: AppHandle,
    video_id: i64,
    refresh: bool,
    exclude: Option<Vec<String>>,
) -> AppResult<Vec<String>> {
    let pool = app.state::<SqlitePool>();
    let logger = app.state::<Logger>();
    logger.api_request(
        "suggest_video_requirements",
        Some(&format!("video_id: {video_id}, refresh: {refresh}")),
    );
    let result = async {
        let row = VideoRepository::get(pool.inner(), video_id)
            .await?
            .ok_or_else(|| AppError::NotFound("视频不存在，可能已被删除".to_string()))?;
        let saved = row.suggestions();
        if !refresh && !saved.is_empty() {
            return Ok(saved);
        }
        let cues = row.cues();
        if cues.is_empty() {
            return Err(AppError::ValidationError("这个视频没有字幕".to_string()));
        }
        let pool_arc = Arc::new(pool.inner().clone());
        let logger_arc = Arc::new(logger.inner().clone());
        let model =
            crate::services::agent_settings::AgentSettingsService::new(pool_arc, logger_arc)
                .model_for(crate::services::agent_settings::AgentTaskKind::Video, None)
                .await?;
        let profile =
            crate::services::prompt_profile::PromptProfileService::load(pool.inner()).await?;
        let sample = crate::services::video_plan::sample_cues(&cues, 250, 10);
        let message = crate::agent::tasks::video_suggest_message(
            &sample,
            cues.len(),
            row.duration_ms,
            &exclude.unwrap_or_default(),
        );
        let suggestions = crate::agent::tasks::suggest_video_requirements(
            &super::agent_paths(&app)?,
            &model,
            &profile,
            &message,
            &logger,
        )
        .await?;
        // 存在视频上，下次打开直接用
        VideoRepository::set_suggestions(pool.inner(), video_id, &suggestions).await?;
        Ok(suggestions)
    }
    .await;
    super::finish(&logger, "suggest_video_requirements", result)
}

/// 全部切片（视频库「片段」）：最新导入的视频在前，同一视频按段序
#[tauri::command]
pub async fn get_clips(app: AppHandle) -> AppResult<Vec<crate::types::video::ClipSummary>> {
    let logger = app.state::<Logger>();
    logger.api_request("get_clips", None);
    let result = async {
        let pool = app.state::<SqlitePool>();
        let mut passages: std::collections::HashMap<i64, crate::types::passage::PassageSummary> =
            crate::repositories::passage_repository::PassageRepository::new(Arc::new(
                pool.inner().clone(),
            ))
            .list(None, None, Some("video"))
            .await?
            .into_iter()
            .map(|p| (p.id, p))
            .collect();
        let data = crate::app_paths::dirs(&app).data;
        let url = url_of(&app);
        Ok(VideoRepository::all_clips(pool.inner())
            .await?
            .into_iter()
            .filter_map(|(clip, video_title)| {
                let passage = passages.remove(&clip.passage_id)?;
                let brief =
                    crate::services::word_materials::clip_brief(&clip, &video_title, &data, &url);
                Some(crate::types::video::ClipSummary {
                    passage,
                    video_id: clip.video_id,
                    video_title,
                    seq: clip.seq,
                    start_ms: clip.start_ms,
                    end_ms: clip.end_ms,
                    clip_url: brief.clip_url,
                    poster_url: brief.poster_url,
                })
            })
            .collect())
    }
    .await;
    super::finish(&logger, "get_clips", result)
}

/// 这个视频有没有指定种类的任务在跑
fn running(app: &AppHandle, video_id: i64, kinds: &[&str]) -> bool {
    !running_ids(app, video_id, kinds).is_empty()
}

/// 这个视频正在进行的这几类任务的编号
fn running_ids(app: &AppHandle, video_id: i64, kinds: &[&str]) -> Vec<String> {
    app.state::<Jobs>()
        .list()
        .into_iter()
        .filter(|job| {
            job.status.is_active()
                && kinds.contains(&job.kind.as_str())
                && job
                    .link
                    .as_ref()
                    .is_some_and(|l| l.params["videoId"] == video_id)
        })
        .map(|job| job.id)
        .collect()
}

/// 有后台任务正在导入 / 规划 / 切分这个视频：这期间规划与字幕时间不能改（翻译字幕不算，它只补中文）
fn busy(app: &AppHandle, video_id: i64) -> bool {
    running(
        app,
        video_id,
        &[
            "video_import",
            "video_plan",
            "video_process",
            "video_refresh",
        ],
    )
}

/// 正在识别（或重新识别）字幕时不能规划、切分：字幕还要被换掉。规划草稿只记时间范围，照样能编辑保存
fn recognizing_check(app: &AppHandle, video_id: i64) -> AppResult<()> {
    if running(app, video_id, &["video_recognize"]) {
        return Err(AppError::ValidationError(
            "正在识别字幕，识别完再规划或切分".to_string(),
        ));
    }
    Ok(())
}

/// 能不能删这个视频（或它的原视频文件）：除了 `busy`，识别字幕也在读原视频
fn in_use(app: &AppHandle, video_id: i64) -> bool {
    busy(app, video_id) || running(app, video_id, &["video_recognize"])
}

/// 字幕时间纠偏（毫秒，正数 = 字幕延后，±10 分钟内）；不改原始时间，显示、规划、切分都按它换算
#[tauri::command]
pub async fn set_video_subtitle_offset(
    app: AppHandle,
    video_id: i64,
    offset_ms: i64,
) -> AppResult<()> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "set_video_subtitle_offset",
        Some(&format!("video_id: {video_id}, offset: {offset_ms}ms")),
    );
    let result = async {
        if offset_ms.abs() > 600_000 {
            return Err(AppError::ValidationError(
                "字幕偏移不能超过 10 分钟".to_string(),
            ));
        }
        if busy(&app, video_id) {
            return Err(AppError::ValidationError(
                "这个视频正在处理，等它完成后再修改".to_string(),
            ));
        }
        let pool = app.state::<SqlitePool>();
        if VideoRepository::set_subtitle_offset(pool.inner(), video_id, offset_ms).await? {
            Ok(())
        } else {
            Err(AppError::NotFound("视频不存在，可能已被删除".to_string()))
        }
    }
    .await;
    super::finish(&logger, "set_video_subtitle_offset", result)
}

/// 提交整理字幕的后台任务（导入时对整部字幕：断句、补中文）
/// `reset`：重新整理——先去掉已有的断句判断再整理；放在模型、路径都准备好之后，任务起不来时字幕不会停在改了一半的状态
async fn spawn_translate(
    app: &AppHandle,
    video_id: i64,
    title: &str,
    range: Option<(i64, i64)>,
    reset: bool,
) -> AppResult<String> {
    let pool = app.state::<SqlitePool>();
    let logger = app.state::<Logger>();
    let pool_arc = Arc::new(pool.inner().clone());
    let logger_arc = Arc::new(logger.inner().clone());
    let job = crate::services::video_translate::VideoTranslateJob {
        model: crate::services::agent_settings::AgentSettingsService::new(
            pool_arc.clone(),
            logger_arc.clone(),
        )
        .model_for(crate::services::agent_settings::AgentTaskKind::Video, None)
        .await?,
        profile: crate::services::prompt_profile::PromptProfileService::load(pool.inner()).await?,
        paths: super::agent_paths(app)?,
        pool: pool_arc,
        logger: logger_arc,
        video_id,
        range,
    };
    if reset {
        crate::services::video_translate::reset_sentences(pool.inner(), video_id).await?;
    }
    Ok(app.state::<Jobs>().spawn(
        JobSpec {
            kind: "video_translate",
            module: Some(JobModule::Videos),
            title: match range {
                Some(_) => format!("翻译一段字幕 · {title}"),
                None => format!("翻译字幕 · {title}"),
            },
            lane: Lane::Agent,
            detached: true,
            link: Some(JobLink::new(
                "video-editor",
                serde_json::json!({
                    "videoId": video_id,
                    "startMs": range.map(|r| r.0),
                    "endMs": range.map(|r| r.1),
                }),
            )),
        },
        move |ctx| job.run(ctx),
    ))
}

#[tauri::command]
pub async fn delete_video(app: AppHandle, video_id: i64) -> AppResult<()> {
    let logger = app.state::<Logger>();
    logger.api_request("delete_video", Some(&format!("video_id: {video_id}")));
    let result = async {
        if in_use(&app, video_id) {
            return Err(AppError::ValidationError(
                "这个视频正在导入或处理，请先在后台任务里停止".to_string(),
            ));
        }
        let pool = app.state::<SqlitePool>();
        video_service::delete(
            &Arc::new(pool.inner().clone()),
            &crate::app_paths::dirs(&app).data,
            video_id,
            &logger,
        )
        .await
    }
    .await;
    super::finish(&logger, "delete_video", result)
}

/// 删除原视频释放空间（切分完成后）
#[tauri::command]
pub async fn delete_video_source(app: AppHandle, video_id: i64) -> AppResult<()> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "delete_video_source",
        Some(&format!("video_id: {video_id}")),
    );
    let pool = app.state::<SqlitePool>();
    let result = async {
        if in_use(&app, video_id) {
            return Err(AppError::ValidationError(
                "这个视频正在导入或处理，请先在后台任务里停止".to_string(),
            ));
        }
        video_service::delete_source(
            pool.inner(),
            &crate::app_paths::dirs(&app).data,
            video_id,
            &logger,
        )
        .await
    }
    .await;
    super::finish(&logger, "delete_video_source", result)
}
