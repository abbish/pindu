//! 试卷（模拟考试）的类型：作答原型、试卷大纲、题目内容 / 答案 / 作答、分数换算。
//!
//! 程序只固定作答原型（怎么作答、怎么判分、怎么显示）；某种考试有哪些部分、题型叫什么、
//! 多难、怎么计分，都由模型按出卷方向给出，写在大纲里（.claude/work/exam-library/plan.md §3）。
//! 规则（校验、判分、换算、现有题组的映射）在 `crate::exam`。
//!
//! JSON 形状：带原型的对象用 `prototype` 字段区分（`"select"` / `"match"` / …），字段名 camelCase。
use super::Id;
use serde::{Deserialize, Serialize};

/// 作答原型
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Prototype {
    /// 选择：从选项里选一个或几个（单选、多选、判断）
    Select,
    /// 匹配：每个条目从共用的选项池里选（标题匹配、信息匹配、配对）
    Match,
    /// 填空：在文章 / 句子 / 表格 / 笔记的空位里写词，可带选词池
    Fill,
    /// 排序：把片段排出顺序
    Order,
    /// 书面作答：写一段文字，AI 按评分标准打分
    Write,
    /// 口头作答：录音回答或朗读
    Speak,
}

impl Prototype {
    pub const ALL: [Prototype; 6] = [
        Prototype::Select,
        Prototype::Match,
        Prototype::Fill,
        Prototype::Order,
        Prototype::Write,
        Prototype::Speak,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Prototype::Select => "select",
            Prototype::Match => "match",
            Prototype::Fill => "fill",
            Prototype::Order => "order",
            Prototype::Write => "write",
            Prototype::Speak => "speak",
        }
    }

    /// 界面与报错里的中文名
    pub fn label(self) -> &'static str {
        match self {
            Prototype::Select => "选择",
            Prototype::Match => "匹配",
            Prototype::Fill => "填空",
            Prototype::Order => "排序",
            Prototype::Write => "书面作答",
            Prototype::Speak => "口头作答",
        }
    }

    /// 能否由代码判分（书面 / 口头作答要 AI 或本机模型评分）
    pub fn is_objective(self) -> bool {
        !matches!(self, Prototype::Write | Prototype::Speak)
    }
}

/// 试卷部分考的技能
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Skill {
    Reading,
    Listening,
    Writing,
    Speaking,
    /// 语言知识（词汇、语法、完形等，不单独属于听说读写）
    Language,
}

impl Skill {
    pub fn label(self) -> &'static str {
        match self {
            Skill::Reading => "阅读",
            Skill::Listening => "听力",
            Skill::Writing => "写作",
            Skill::Speaking => "口语",
            Skill::Language => "语言知识",
        }
    }
}

/// 口头作答的方式
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SpeakMode {
    /// 朗读给定的文字（本机发音评估）
    ReadAloud,
    /// 回答问题 / 话题陈述（转写后 AI 按评分标准评）
    Respond,
}

/// 匹配题的一个选项
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BankOption {
    /// 选项编号，如 "A"、"i"
    pub key: String,
    pub text: String,
}

/// 评分标准的一个维度
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Criterion {
    /// 维度名，如「任务完成」「词汇」
    pub name: String,
    /// 这一维的满分
    pub max: f64,
    /// 各档的说明（给评分的模型看）
    #[serde(default)]
    pub descriptors: Option<String>,
}

/// 写作 / 口语的评分标准
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Rubric {
    pub criteria: Vec<Criterion>,
}

/// 题组的参数（一组题共用），按原型区分
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(
    tag = "prototype",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum GroupParams {
    Select {
        /// 共用的选项（如 True / False / Not Given）；为空时每题自带选项
        #[serde(default)]
        options: Vec<String>,
        /// 多选
        #[serde(default)]
        multi: bool,
        /// 多选按选对的比例给分（选错的抵消选对的）
        #[serde(default)]
        partial: bool,
    },
    Match {
        /// 选项池，可以比条目多；规划时可以先空着（跟着文章走，出题时写）
        #[serde(default)]
        bank: Vec<BankOption>,
        /// 一个选项能否用于多个条目
        #[serde(default)]
        reuse: bool,
    },
    Fill {
        /// 版式（Markdown：文章 / 表格 / 笔记），空位写 `[[n]]`，n 是这组第几空（从 1 开始）；
        /// 为空时每题自带一句话，里面有自己的空位
        #[serde(default)]
        layout: Option<String>,
        /// 选词池；为空时自己写
        #[serde(default)]
        bank: Vec<String>,
        /// 每空最多几个词
        #[serde(default)]
        max_words: Option<u32>,
    },
    Order {
        /// 按位置给部分分
        #[serde(default)]
        partial: bool,
    },
    Write {
        rubric: Rubric,
        #[serde(default)]
        min_words: Option<u32>,
        #[serde(default)]
        max_words: Option<u32>,
    },
    Speak {
        mode: SpeakMode,
        /// 回答题必须有；朗读题可以没有（只看发音）
        #[serde(default)]
        rubric: Option<Rubric>,
        /// 准备时间（秒）
        #[serde(default)]
        prep_sec: Option<u32>,
        /// 作答时间上限（秒）
        speak_sec: u32,
    },
}

impl GroupParams {
    pub fn prototype(&self) -> Prototype {
        match self {
            GroupParams::Select { .. } => Prototype::Select,
            GroupParams::Match { .. } => Prototype::Match,
            GroupParams::Fill { .. } => Prototype::Fill,
            GroupParams::Order { .. } => Prototype::Order,
            GroupParams::Write { .. } => Prototype::Write,
            GroupParams::Speak { .. } => Prototype::Speak,
        }
    }
}

/// 一道小题的内容（给学习者看的部分），按原型区分
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(
    tag = "prototype",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ItemContent {
    Select {
        stem: String,
        /// 题组没有共用选项时，这道题的选项
        #[serde(default)]
        options: Vec<String>,
    },
    Match {
        /// 条目文字（或段落编号，如 "Paragraph B"）
        prompt: String,
    },
    Fill {
        /// 这一空的编号（版式或本题文字里的 `[[n]]`）
        blank: u32,
        /// 题组没有版式时，含这一空的那句话
        #[serde(default)]
        text: Option<String>,
    },
    Order {
        /// 打乱后显示的片段
        segments: Vec<String>,
    },
    Write {
        prompt: String,
        /// 参考范文（交卷后显示，也给评分参考）
        #[serde(default)]
        reference: Option<String>,
    },
    Speak {
        prompt: String,
        /// 朗读题要读的文字
        #[serde(default)]
        text: Option<String>,
    },
}

impl ItemContent {
    pub fn prototype(&self) -> Prototype {
        match self {
            ItemContent::Select { .. } => Prototype::Select,
            ItemContent::Match { .. } => Prototype::Match,
            ItemContent::Fill { .. } => Prototype::Fill,
            ItemContent::Order { .. } => Prototype::Order,
            ItemContent::Write { .. } => Prototype::Write,
            ItemContent::Speak { .. } => Prototype::Speak,
        }
    }
}

/// 标准答案（交卷前不发给作答页）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(
    tag = "prototype",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ItemAnswer {
    Select {
        /// 正确选项的下标
        correct: Vec<usize>,
    },
    Match {
        key: String,
    },
    Fill {
        /// 可接受的写法，任一相同即对
        accepted: Vec<String>,
    },
    Order {
        /// 正确顺序：依次是 `segments` 的下标
        order: Vec<usize>,
    },
    Write {},
    Speak {},
}

impl ItemAnswer {
    pub fn prototype(&self) -> Prototype {
        match self {
            ItemAnswer::Select { .. } => Prototype::Select,
            ItemAnswer::Match { .. } => Prototype::Match,
            ItemAnswer::Fill { .. } => Prototype::Fill,
            ItemAnswer::Order { .. } => Prototype::Order,
            ItemAnswer::Write {} => Prototype::Write,
            ItemAnswer::Speak {} => Prototype::Speak,
        }
    }
}

/// 学习者的作答
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(
    tag = "prototype",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ItemResponse {
    Select {
        chosen: Vec<usize>,
    },
    Match {
        key: String,
    },
    Fill {
        text: String,
    },
    Order {
        order: Vec<usize>,
    },
    Write {
        text: String,
    },
    Speak {
        /// 录音文件名（作答目录下）
        #[serde(default)]
        file: Option<String>,
        /// 转写的文字（评分时补上）
        #[serde(default)]
        transcript: Option<String>,
    },
}

impl ItemResponse {
    pub fn prototype(&self) -> Prototype {
        match self {
            ItemResponse::Select { .. } => Prototype::Select,
            ItemResponse::Match { .. } => Prototype::Match,
            ItemResponse::Fill { .. } => Prototype::Fill,
            ItemResponse::Order { .. } => Prototype::Order,
            ItemResponse::Write { .. } => Prototype::Write,
            ItemResponse::Speak { .. } => Prototype::Speak,
        }
    }
}

/// 原卷上的一块插图：第几页（从 1 开始）+ 页面内的相对方框 `[x0, y0, x1, y1]`（0–1）。
/// 界面从原卷页面图里裁出这一块显示（D91）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Figure {
    pub page: u32,
    pub rect: [f64; 4],
}

/// 答案从哪来（照原卷录入的题才有）
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AnswerFrom {
    /// 原卷的答案（答案页、参考答案）
    Paper,
    /// 原卷没有答案，AI 做的，要核对
    Ai,
    /// 学习者改过或确认过
    User,
}

impl AnswerFrom {
    pub fn as_str(self) -> &'static str {
        match self {
            AnswerFrom::Paper => "paper",
            AnswerFrom::Ai => "ai",
            AnswerFrom::User => "user",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "paper" => Some(AnswerFrom::Paper),
            "ai" => Some(AnswerFrom::Ai),
            "user" => Some(AnswerFrom::User),
            _ => None,
        }
    }
}

/// 小题和原卷的对应（照原卷录入的题才有，AI 出的新题都为空）
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ItemSource {
    /// 原题号（如 "5"、"(3)"）；为空时作答页连续编号
    #[serde(default)]
    pub label: Option<String>,
    /// 这道题的插图
    #[serde(default)]
    pub figure: Option<Figure>,
    /// 答案从哪来
    #[serde(default)]
    pub answer_from: Option<AnswerFrom>,
    /// 待核对的说明；为空表示不用核对
    #[serde(default)]
    pub doubt: Option<String>,
}

/// 一道小题（出题结果、改题请求）：内容 + 答案；分值取题组的 `points`
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ItemDraft {
    pub content: ItemContent,
    pub answer: ItemAnswer,
    /// 解析（交卷后显示）
    #[serde(default)]
    pub explanation: Option<String>,
    /// 和原卷的对应（照原卷录入）
    #[serde(default)]
    pub source: ItemSource,
}

/// 题组的材料从哪来
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(
    tag = "source",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum GroupMaterial {
    /// 不需要材料（语法填空、写作题等）
    #[default]
    None,
    /// 短文库里的一篇（含场景片段）
    Passage { passage_id: Id },
    /// 要写一篇新文章（存进短文库），`brief` 是写什么样的；同一篇出几组题时这几组的 `key` 相同
    NewPassage {
        /// 同 `key` 的几组只要一组写了就行，其余可以空着
        #[serde(default)]
        brief: String,
        #[serde(default)]
        key: Option<String>,
    },
    /// 用词汇本里的词出题
    WordBook { book_id: Id },
}

/// 大纲里的一个题组：题型名称（考试里的叫法）+ 原型参数 + 题量与分值 + 材料 + 出题要求
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OutlineGroup {
    /// 已保存的题组的编号；新的为空（模型规划时不写）。改大纲时带着它，题目没受影响的就保留
    #[serde(default)]
    pub id: Option<Id>,
    /// 题型名称，如「标题匹配」「Matching Headings」
    pub type_name: String,
    /// 给学习者的作答说明
    #[serde(default)]
    pub instructions: String,
    pub params: GroupParams,
    /// 几道小题（填空是几空）
    pub count: u32,
    /// 每题几分
    pub points: f64,
    #[serde(default)]
    pub material: GroupMaterial,
    /// 给出题的要求（考什么、难度、注意事项）
    #[serde(default)]
    pub brief: Option<String>,
    /// 听力材料最多播放几遍（只用于听力部分）
    #[serde(default)]
    pub plays: Option<u32>,
    /// 复制自哪个已有题组（只作说明）
    #[serde(default)]
    pub source_set_id: Option<Id>,
}

/// 大纲里的一个部分
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OutlineSection {
    /// 已保存的部分的编号；新的为空
    #[serde(default)]
    pub id: Option<Id>,
    pub skill: Skill,
    pub title: String,
    #[serde(default)]
    pub instructions: Option<String>,
    /// 这一部分限时（秒）；为空不限时
    #[serde(default)]
    pub time_limit_sec: Option<u32>,
    /// 这一部分的原始分怎么换算
    #[serde(default)]
    pub conversion: Option<SectionConversion>,
    pub groups: Vec<OutlineGroup>,
}

/// 试卷大纲：模型规划的结果，也是界面与 AI 老师改结构时整体提交的对象
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExamOutline {
    pub sections: Vec<OutlineSection>,
    /// 参考分的算法；为空只显示原始分
    #[serde(default)]
    pub scale: Option<ExamScale>,
}

/// 一部分原始分的换算
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum SectionConversion {
    /// 按得分比例换成 0–max
    Linear { max: f64 },
    /// 查表：得分率（0–1）达到 `min` 就是 `value`；`min` 从高到低排列，最后一档 `min` 为 0
    Table { steps: Vec<ScaleStep> },
}

/// 换算表的一档
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ScaleStep {
    /// 这一部分的得分率下限（0–1）
    pub min: f64,
    pub value: f64,
}

/// 整卷参考分怎么得出
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ScaleAggregate {
    /// 各部分（换算后）相加
    Sum,
    /// 各部分换算后取平均，可按 `roundTo` 取整（如 0.5）
    Average {
        #[serde(default)]
        round_to: Option<f64>,
    },
    /// 全卷得分率换成 0–max
    Linear { max: f64 },
}

/// 参考分的算法（来自模型对这场考试的理解，界面叫「参考分」）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExamScale {
    /// 分数的名字，如「雅思总分」「四级总分」
    pub label: String,
    pub aggregate: ScaleAggregate,
}

/// 换算后的参考分
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReportedScore {
    pub label: String,
    pub value: f64,
    /// 满分（能算出时）
    pub max: Option<f64>,
    /// 各部分换算后的分数（没有换算的为 None）
    pub sections: Vec<Option<f64>>,
}

// ==================== 试卷（存储与命令） ====================

/// 出卷方向：每一项都是提示词里的一个变量（plan §3.2）
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExamDirection {
    /// 参照的考试（自由文字，如「雅思学术类」「江苏中考」）；为空按水平与要求设计
    #[serde(default)]
    pub exam_style: Option<String>,
    /// 要考的技能
    #[serde(default)]
    pub skills: Vec<Skill>,
    /// 难度（自由文字，如「比真题简单一些」）
    #[serde(default)]
    pub difficulty: Option<String>,
    /// 主题
    #[serde(default)]
    pub topic: Option<String>,
    /// 其它要求（时长、题量、侧重点……）
    #[serde(default)]
    pub requirements: Option<String>,
    /// 样卷分析出的结构描述（上传样卷后写入，规划时优先于模型自己的了解）
    #[serde(default)]
    pub sample: Option<String>,
    /// 学习者选的素材（规划时优先用来出对应的部分）
    #[serde(default)]
    pub materials: Vec<DirectionMaterial>,
}

/// 出卷方向里选的一份素材
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DirectionMaterial {
    /// passage（短文或场景片段）/ word_book（词汇本）
    pub kind: String,
    pub id: Id,
}

/// 试卷从哪来
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ExamOrigin {
    /// AI 按出卷方向出的新卷
    #[default]
    Generated,
    /// 照原卷录入（D91）
    Transcribed,
}

impl ExamOrigin {
    pub fn parse(raw: &str) -> Self {
        if raw == "transcribed" {
            ExamOrigin::Transcribed
        } else {
            ExamOrigin::Generated
        }
    }
}

/// 试卷列表项
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamSummary {
    pub id: Id,
    pub title: String,
    pub description: Option<String>,
    pub status: String,
    /// AI 出的新卷 / 照原卷录入
    pub origin: ExamOrigin,
    pub exam_style: Option<String>,
    pub skills: Vec<Skill>,
    pub section_count: i64,
    pub group_count: i64,
    /// 还没出好题的题组数
    pub pending_groups: i64,
    pub item_count: i64,
    pub total_score: f64,
    /// 考试时长（秒）：整张卷子一个倒计时；为空不限时
    pub time_limit_sec: Option<i64>,
    pub tags: Vec<crate::types::material::Tag>,
    pub created_at: String,
    pub updated_at: String,
}

/// 一道已保存的小题
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExamItem {
    pub id: Id,
    pub content: ItemContent,
    pub answer: ItemAnswer,
    pub explanation: Option<String>,
    /// 和原卷的对应（照原卷录入）
    pub source: ItemSource,
}

/// 已保存的题组：大纲里的题组 + 出题状态 + 小题
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExamGroupDetail {
    #[serde(flatten)]
    pub group: OutlineGroup,
    /// pending 还没出题 / ready 出好了 / failed 出题失败
    pub status: String,
    pub error: Option<String>,
    /// 照原卷录入：这组在原卷的第几页（不随大纲修改，录入时写）
    pub pages: Vec<u32>,
    /// 照原卷录入：这组的插图
    pub figures: Vec<Figure>,
    pub items: Vec<ExamItem>,
}

/// 已保存的部分
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExamSectionDetail {
    pub id: Id,
    pub skill: Skill,
    pub title: String,
    pub instructions: Option<String>,
    pub time_limit_sec: Option<u32>,
    pub conversion: Option<SectionConversion>,
    pub groups: Vec<ExamGroupDetail>,
}

/// 试卷详情（含答案，给详情页与 AI 老师；作答页另有不含答案的版本）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamDetail {
    #[serde(flatten)]
    pub summary: ExamSummary,
    pub direction: ExamDirection,
    /// 模型对这场考试的理解（Markdown）
    pub understanding: Option<String>,
    pub scale: Option<ExamScale>,
    pub model_name: Option<String>,
    /// 照原卷录入的说明（没录的部分、整体拿不准的地方）
    pub source_note: Option<String>,
    /// 原卷有几页；不是录入的为空
    pub source_pages: Option<u32>,
    pub sections: Vec<ExamSectionDetail>,
}

/// 一种作答原型的说明（界面的大纲编辑、AI 老师拼大纲时看）
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrototypeInfo {
    pub prototype: Prototype,
    pub label: String,
    pub description: String,
    /// 代码能否判分（书面 / 口头作答由 AI 评分）
    pub objective: bool,
    /// 一个题组的 params 示例
    pub params_example: serde_json::Value,
    /// 一道小题的示例（content + answer）
    pub item_example: serde_json::Value,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateExamRequest {
    /// 为空时按参照的考试起名
    #[serde(default)]
    pub title: Option<String>,
    pub direction: ExamDirection,
    /// 照这份试卷的结构（复制部分与题组，不复制题目）
    #[serde(default)]
    pub copy_from_exam_id: Option<Id>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateExamDirectionRequest {
    pub exam_id: Id,
    pub direction: ExamDirection,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateExamInfoRequest {
    pub exam_id: Id,
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    /// 考试时长（秒）：不传不改，0 不限时
    #[serde(default)]
    pub time_limit_sec: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveExamOutlineRequest {
    pub exam_id: Id,
    pub outline: ExamOutline,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddExamQuestionSetRequest {
    pub exam_id: Id,
    pub set_id: Id,
    /// 放进哪个部分；为空时按题组的练习方式新建一个部分
    #[serde(default)]
    pub section_id: Option<Id>,
}

/// 照原卷录入（D91）：没有 `exam_id` 时新建一份录入的试卷并录全部；有 `exam_id` + `group_ids` 时重录这几组
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartExamTranscriptionRequest {
    /// 原卷文件（PDF、图片、Word 的完整路径）；重录时不用
    #[serde(default)]
    pub files: Vec<String>,
    /// 试卷名称；为空用原卷上的
    #[serde(default)]
    pub title: Option<String>,
    /// 给 AI 的说明（如「答案在最后一页」「只录 2–3 页」）
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub exam_id: Option<Id>,
    #[serde(default)]
    pub group_ids: Vec<Id>,
    /// 重录时的说明（如「第 5 题的选项抄错了」）
    #[serde(default)]
    pub group_note: Option<String>,
}

/// 原卷的一页（界面对照原卷、裁插图用）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExamSourcePage {
    pub n: u32,
    /// 本机图片地址；服务没启动或文件没了为空
    pub url: Option<String>,
    /// 来自哪个上传的文件
    pub origin: String,
    /// PDF 的第几页
    pub origin_page: Option<u32>,
}

/// 照原卷录入的原卷：每页的图与录入说明
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExamSource {
    pub exam_id: Id,
    pub pages: Vec<ExamSourcePage>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateExamItemRequest {
    pub item_id: Id,
    pub item: ItemDraft,
    /// 学习者对照原卷改好了：清掉待核对，AI 给的答案记为学习者确认过（照原卷录入，D91）
    #[serde(default)]
    pub resolved: bool,
    /// 去掉这道题的插图（`item.source.figure` 为空表示不改）
    #[serde(default)]
    pub clear_figure: bool,
}

/// 改一个题组（不动题目）：题型名称、作答说明、每题分值；照原卷录入的题组还可以补听力原文、改插图
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateExamGroupRequest {
    pub group_id: Id,
    pub type_name: String,
    #[serde(default)]
    pub instructions: String,
    pub points: f64,
    /// 听力原文（贴进来的整段文字，按句存成短文挂到这组）；为空不改
    #[serde(default)]
    pub script: Option<String>,
    /// 这组的插图；为空不改
    #[serde(default)]
    pub figures: Option<Vec<Figure>>,
    /// 这组的参数（填空的版式与词库、共用选项、配对的选项列）；为空不改，作答原型不能换
    #[serde(default)]
    pub params: Option<GroupParams>,
}

/// 改一部分的标题与说明（不动题组；计时按整张卷子，见试卷的考试时长）
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateExamSectionRequest {
    pub section_id: Id,
    pub title: String,
    /// 这一部分的总说明；为空就不显示
    #[serde(default)]
    pub instructions: Option<String>,
}

// ==================== 作答（模拟考试） ====================

/// 作答页用的材料：短文的英文（阅读题显示，听力题朗读）；场景片段另由 get_passage_video 取播放地址
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PaperPassage {
    pub id: Id,
    pub title: String,
    /// 逐句英文
    pub sentences: Vec<String>,
    /// 是视频切出的场景片段（听力播原声）
    pub is_clip: bool,
}

/// 作答页的一道题（不含答案）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PaperItem {
    pub id: Id,
    pub content: ItemContent,
    /// 原题号；为空时连续编号
    pub label: Option<String>,
    pub figure: Option<Figure>,
}

/// 作答页的一组题
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PaperGroup {
    pub id: Id,
    pub type_name: String,
    pub instructions: String,
    pub params: GroupParams,
    pub points: f64,
    pub plays: Option<u32>,
    pub passage: Option<PaperPassage>,
    /// 这组的插图（照原卷录入）
    pub figures: Vec<Figure>,
    pub items: Vec<PaperItem>,
}

/// 作答页的一个部分
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PaperSection {
    pub id: Id,
    pub skill: Skill,
    pub title: String,
    pub instructions: Option<String>,
    pub time_limit_sec: Option<u32>,
    pub score: f64,
    pub groups: Vec<PaperGroup>,
}

/// 作答页拿到的试卷（不含答案）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamPaper {
    pub exam_id: Id,
    pub title: String,
    pub exam_style: Option<String>,
    pub total_score: f64,
    /// 考试时长（秒）；为空不限时
    pub time_limit_sec: Option<i64>,
    pub sections: Vec<PaperSection>,
}

/// 一道题的作答与得分
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExamResponseView {
    pub item_id: Id,
    pub response: ItemResponse,
    /// 得分（主观题评分前为空）
    pub score: Option<f64>,
    pub max_score: Option<f64>,
    pub feedback: Option<ResponseFeedback>,
}

/// 主观题的评语
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ResponseFeedback {
    /// 各维度得分（与评分标准的维度一一对应）
    #[serde(default)]
    pub criteria: Vec<CriterionScore>,
    #[serde(default)]
    pub comment: Option<String>,
    /// 改进示例
    #[serde(default)]
    pub suggestion: Option<String>,
    /// 口语：转写出来的文字
    #[serde(default)]
    pub transcript: Option<String>,
    /// 朗读：本机发音评估的分数（0–100）
    #[serde(default)]
    pub pronunciation: Option<f64>,
}

/// 一个维度的得分
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CriterionScore {
    pub name: String,
    pub score: f64,
    pub max: f64,
}

/// 一个部分的成绩
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SectionScore {
    pub section_id: Id,
    pub title: String,
    pub skill: Skill,
    pub raw: f64,
    pub full: f64,
    /// 换算后的分数（这一部分有换算时）
    pub converted: Option<f64>,
}

/// 作答状态：in_progress 作答中 / submitted 已交卷、主观题评分中 / graded 成绩已出
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamAttemptBrief {
    pub id: Id,
    pub exam_id: Id,
    pub plan_id: Option<Id>,
    pub status: String,
    pub score: Option<f64>,
    pub total: Option<f64>,
    pub reported: Option<ReportedScore>,
    pub sections: Vec<SectionScore>,
    pub started_at: String,
    pub submitted_at: Option<String>,
    pub graded_at: Option<String>,
}

/// 一次作答的全部内容（交卷后带标准答案与解析）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamAttempt {
    #[serde(flatten)]
    pub brief: ExamAttemptBrief,
    /// 各部分已用时间（部分编号 → 毫秒）
    pub section_elapsed: std::collections::HashMap<String, i64>,
    /// 听力材料已经播了几遍（材料的短文编号 → 遍数），随作答存库
    pub listen_plays: std::collections::HashMap<Id, u32>,
    pub current_section: Option<Id>,
    pub grading_error: Option<String>,
    pub responses: Vec<ExamResponseView>,
    /// 交卷后的标准答案与解析
    pub answers: Vec<ExamAnswerView>,
}

/// 一道题的标准答案（交卷后才给）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExamAnswerView {
    pub item_id: Id,
    pub answer: ItemAnswer,
    pub explanation: Option<String>,
    /// 书面作答的参考范文
    pub reference: Option<String>,
}

/// 保存作答（定时与切题时）
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveExamResponsesRequest {
    pub attempt_id: Id,
    #[serde(default)]
    pub responses: Vec<ResponseInput>,
    #[serde(default)]
    pub section_elapsed: std::collections::HashMap<String, i64>,
    /// 听力材料已经播了几遍（短文编号 → 遍数）：只收这份卷子听力部分的材料，只增不减，不超过该组的播放上限
    #[serde(default)]
    pub listen_plays: std::collections::HashMap<Id, u32>,
    #[serde(default)]
    pub current_section: Option<Id>,
}

/// 一道题的作答；`response` 为空表示清掉
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResponseInput {
    pub item_id: Id,
    #[serde(default)]
    pub response: Option<ItemResponse>,
}

// ==================== 计划里的模拟考试 ====================

/// 计划里的一场模拟考试
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanExamTask {
    pub id: Id,
    pub plan_id: Id,
    pub plan_name: String,
    /// 计划状态（Active 等；暂停 / 结束时不能考）
    pub plan_status: String,
    pub exam_id: Id,
    pub title: String,
    /// 试卷是否出好题（draft 时还不能考）
    pub exam_status: String,
    pub scheduled_date: String,
    /// completed 已考 / due 今天 / overdue 过了日期还没考 / upcoming 以后
    pub status: String,
    pub attempt_id: Option<Id>,
    pub completed_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddExamToPlanRequest {
    pub plan_id: Id,
    pub exam_id: Id,
    /// 哪天考（本地日期 YYYY-MM-DD）
    pub scheduled_date: String,
}

// ==================== AI 规划、出题、评分、样卷 ====================

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartExamPlanningRequest {
    pub exam_id: Id,
    /// 看过「它的理解」后的修改意见；有上一版规划时按意见改
    #[serde(default)]
    pub feedback: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartExamGenerationRequest {
    pub exam_id: Id,
    /// 只出这几组；为空出全部还没出好的
    #[serde(default)]
    pub group_ids: Vec<Id>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartExamAnalysisRequest {
    pub exam_id: Id,
    /// 样卷文件（PDF、图片、Word；几张照片可以一起）
    pub files: Vec<String>,
}

/// 样卷的分析结果
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExamSampleAnalysis {
    pub structure: String,
    pub exam_style: Option<String>,
    pub skills: Vec<Skill>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveExamRecordingRequest {
    pub attempt_id: Id,
    pub item_id: Id,
    /// 16kHz 单声道 16 位 PCM 的 base64
    pub audio: String,
}
