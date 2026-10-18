//! 学习计划起名字和说明（D78）：新建计划时不再让学习者填，建好后在「准备学习计划」里由 AI 起好；
//! 学习者在这之前已经改过名字的不覆盖。

use crate::agent::config::AgentPaths;
use crate::agent::tasks;
use crate::error::AppResult;
use crate::logger::Logger;
use crate::services::agent_settings::{AgentSettingsService, AgentTaskKind};
use crate::services::plan_passages::PlanPassageService;
use crate::services::prompt_profile::PromptProfileService;
use crate::services::study_plan::StudyPlanService;
use crate::types::common::Id;
use sqlx::SqlitePool;
use std::sync::Arc;

pub struct PlanNamingService {
    pool: Arc<SqlitePool>,
    logger: Arc<Logger>,
}

impl PlanNamingService {
    pub fn new(pool: Arc<SqlitePool>, logger: Arc<Logger>) -> Self {
        Self { pool, logger }
    }

    /// 计划信息 → 发给模型的用户消息：练什么、素材、练习方法与起止日期、一部分单词
    async fn message(&self, plan_id: Id) -> AppResult<(String, String)> {
        let plans = StudyPlanService::new(self.pool.clone(), self.logger.clone());
        let plan = plans.get_study_plan(plan_id).await?;
        let words = plans.get_plan_words(plan_id).await?;
        let tasks = PlanPassageService::new(self.pool.clone(), self.logger.clone())
            .get_plan_passages(plan_id)
            .await?;
        let method = match plan.practice_mode.as_str() {
            "sprint" => "突击（一天学完）",
            "standard" => "标准",
            _ => "长期记忆",
        };
        let mut lines = vec![
            format!("现在的名字（按素材自动起的）：{}", plan.name),
            format!(
                "练习方法：{method}；起止：{} – {}",
                plan.start_date.clone().unwrap_or_default(),
                plan.end_date.clone().unwrap_or_default()
            ),
        ];
        if !words.is_empty() {
            let sample: Vec<String> = words
                .iter()
                .take(30)
                .map(|w| format!("{}（{}）", w.word, w.meaning))
                .collect();
            lines.push(format!(
                "单词拼读：{} 个词，比如 {}",
                words.len(),
                sample.join("、")
            ));
        }
        if !tasks.is_empty() {
            let items: Vec<String> = tasks
                .iter()
                .map(|t| {
                    let kind = match (t.set_id, t.mode.as_str()) {
                        (None, _) if !t.awaiting_set => "朗读",
                        (_, "listening") => "听力理解",
                        (_, "vocab") => "词汇理解",
                        _ => "阅读理解",
                    };
                    format!("{kind}《{}》", t.title)
                })
                .collect();
            lines.push(format!("练习：{}", items.join("、")));
        }
        Ok((lines.join("\n"), plan.name))
    }

    /// 起名字并保存；`auto_name` 是建计划时自动起的名字，现在的名字已经不是它（学习者改过）时不覆盖。
    /// 返回新名字（没改时为 None）
    pub async fn name_plan(
        &self,
        plan_id: Id,
        auto_name: &str,
        paths: &AgentPaths,
    ) -> AppResult<Option<String>> {
        let auto_name = auto_name.trim();
        let (message, current) = self.message(plan_id).await?;
        if current.trim() != auto_name {
            return Ok(None);
        }
        let model = AgentSettingsService::new(self.pool.clone(), self.logger.clone())
            .model_for(AgentTaskKind::Plan, None)
            .await?;
        let profile = PromptProfileService::load(&self.pool).await?;
        let (name, description) =
            tasks::plan_name(paths, &model, &profile, &message, &self.logger).await?;
        let plans = StudyPlanService::new(self.pool.clone(), self.logger.clone());
        // 起名字期间学习者改了名字：不覆盖；学习者写了说明的保留，AI 没给说明时也不清空
        let now = plans.get_study_plan(plan_id).await?;
        if now.name.trim() != auto_name {
            return Ok(None);
        }
        let keep = !now.description.trim().is_empty() || description.trim().is_empty();
        plans
            .update_basic_info(
                plan_id,
                &name,
                Some(if keep { &now.description } else { &description }),
            )
            .await?;
        Ok(Some(name))
    }
}
