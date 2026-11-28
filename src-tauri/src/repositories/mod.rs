// 数据访问层 - Repository 模式

pub mod ai_model_repository;
pub mod calendar_repository;
#[cfg(debug_assertions)]
pub mod diagnostics_repository;
pub mod dialogue_repository;
pub mod exam_attempt_repository;
pub mod exam_repository;
pub mod growth_repository;
pub mod lan_package_repository;
pub mod lan_repository;
pub mod material_word_repository;
pub mod passage_guide_repository;
pub mod passage_repository;
pub mod passage_word_repository;
pub mod plan_exam_repository;
pub mod plan_pace_repository;
pub mod plan_passage_repository;
pub mod practice_metrics;
pub mod practice_record_repository;
pub mod practice_repository;
pub mod pronunciation_repository;
pub mod sentence_analysis_repository;
pub mod settings_repository;
pub mod srs_repository;
pub mod statistics_repository;
pub mod study_plan_repository;
pub mod study_schedule_repository;
pub mod tag_repository;
pub mod tts_repository;
pub mod tutor_repository;
pub mod video_repository;
pub mod word_card_repository;
pub mod word_repository;
pub mod wordbook_repository;

// 导出常用的 Repository 类型
