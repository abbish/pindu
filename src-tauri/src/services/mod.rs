//! 业务逻辑服务层
//!
//! Service 层负责:
//! - 业务逻辑封装
//! - 跨 Repository 的协调
//! - 事务管理
//! - 数据验证和转换

pub mod agent_settings;
pub mod ai_model;
pub mod badges;
pub mod calendar;
pub mod clip_alignment;
pub mod clip_guide;
#[cfg(debug_assertions)]
pub mod diagnostics;
pub mod dialogue;
#[cfg(test)]
mod dialogue_eval;
pub mod dialogue_material;
pub mod dialogue_rules;
pub mod exam;
pub mod exam_analysis;
pub mod exam_attempt;
pub mod exam_generation;
pub mod exam_grading;
pub mod exam_source;
pub mod exam_transcription;
pub mod growth;
pub mod growth_note;
pub mod lan_export;
pub mod lan_import;
pub mod lan_settings;
pub mod log_settings;
pub mod material_read;
pub mod material_settings;
pub mod passage;
pub mod passage_import;
pub mod passage_import_files;
pub mod passage_import_service;
pub mod passage_rules;
pub mod phonics_analysis;
pub mod plan_exams;
pub mod plan_materials;
pub mod plan_naming;
pub mod plan_pace;
pub mod plan_passages;
pub mod practice;
pub mod practice_records;
pub mod prompt_profile;
pub mod pronunciation;
pub mod pronunciation_settings;
pub mod provider_errors;
pub mod provider_presets;
pub mod sentence_analysis;
pub mod sentences;
pub mod setup;
pub mod setup_ai;
pub mod srs;
pub mod statistics;
pub mod study_plan;
pub mod study_plan_generation;
pub mod study_planning;
pub mod subtitle;
pub mod subtitle_discovery;
pub mod subtitle_recognition;
pub mod tag;
pub mod tts;
pub mod tutor_chat;
pub mod tutor_skills;
pub mod video;
pub mod video_plan;
pub mod video_processing;
pub mod video_translate;
pub mod word;
pub mod word_analysis_job;
pub mod word_book_practice;
pub mod word_cards;
pub mod word_examples;
pub mod word_explanation;
pub mod word_extraction;
pub mod word_forms;
pub mod word_materials;
pub mod word_tutor;
pub mod wordbook;

// 重新导出服务
pub use calendar::*;
pub use practice::*;
pub use word::*;
