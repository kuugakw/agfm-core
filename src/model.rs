//! 共享的枚举与轻量数据模型。

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::MemoryError;

macro_rules! string_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident { $($variant:ident => $text:literal),+ $(,)? }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name {
            $($variant),+
        }

        impl $name {
            /// 所有合法取值，顺序与声明顺序一致。
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            /// 序列化 / CLI 使用的规范字符串。
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $text),+
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl FromStr for $name {
            type Err = MemoryError;

            fn from_str(raw: &str) -> Result<Self, Self::Err> {
                match raw {
                    $($text => Ok(Self::$variant),)+
                    other => Err(MemoryError::InvalidInput(format!(
                        "'{}' 不是有效的 {}，可选值: {}",
                        other,
                        stringify!($name),
                        Self::ALL
                            .iter()
                            .map(|value| value.as_str())
                            .collect::<Vec<_>>()
                            .join(" / ")
                    ))),
                }
            }
        }
    };
}

string_enum! {
    /// 动作 / 决策的风险等级。
    pub enum RiskLevel {
        Low => "low",
        Medium => "medium",
        High => "high",
    }
}

string_enum! {
    /// 一条流水是否经过验证。
    pub enum VerifyStatus {
        Pending => "pending",
        Pass => "pass",
        Fail => "fail",
        Skip => "skip",
    }
}

string_enum! {
    /// 临时流水的粗分类。第一层只做粗分类，不做精细语义判断。
    pub enum CoarseType {
        Action => "action",
        Screenshot => "screenshot",
        Decision => "decision",
        Error => "error",
        Reasoning => "reasoning",
        State => "state",
        Unknown => "unknown",
    }
}

impl CoarseType {
    /// 写入上下文时使用的大写标签。
    pub const fn context_label(self) -> &'static str {
        match self {
            Self::Action => "ACTION",
            Self::Screenshot => "SCREENSHOT",
            Self::Decision => "DECISION",
            Self::Error => "ERROR",
            Self::Reasoning => "REASONING",
            Self::State => "STATE",
            Self::Unknown => "UNKNOWN",
        }
    }

    /// 粗分类到归档分类的路由表。
    pub const fn archive_category(self) -> ArchiveCategory {
        match self {
            Self::Action => ArchiveCategory::ActionLogs,
            Self::Decision => ArchiveCategory::DecisionsReasoning,
            Self::Error => ArchiveCategory::ErrorsFixes,
            Self::Screenshot => ArchiveCategory::UiFacts,
            Self::Reasoning => ArchiveCategory::DecisionsReasoning,
            Self::State => ArchiveCategory::BehaviorTristate,
            Self::Unknown => ArchiveCategory::ActionLogs,
        }
    }
}

string_enum! {
    /// 第二层分类归档的目标类别。
    pub enum ArchiveCategory {
        UiFacts => "ui_facts",
        ActionLogs => "action_logs",
        DecisionsReasoning => "decisions_reasoning",
        UiMaps => "ui_maps",
        ErrorsFixes => "errors_fixes",
        BehaviorTristate => "behavior_tristate",
        Snapshots => "snapshots",
    }
}

string_enum! {
    /// 决策审查的结论。
    pub enum ReviewOutcome {
        Approved => "approved",
        Rejected => "rejected",
        NeedsMoreInfo => "needs_more_info",
    }
}

string_enum! {
    /// 知识来源的可信层级。
    ///
    /// `Model` 是默认值：模型自述默认未确认、检索时降权；
    /// 只有宿主应用 / 用户确认后才应升为 `User`，或由调用方显式标记 `verified`。
    pub enum Provenance {
        Model => "model",
        User => "user",
        Authored => "authored",
    }
}

#[allow(clippy::derivable_impls)] // 由 string_enum! 生成，不能为单个枚举派生 Default。
impl Default for Provenance {
    fn default() -> Self {
        Self::Model
    }
}

string_enum! {
    /// 行为三态：使用中 / 已完成 / 已退场。
    pub enum BehaviorStatus {
        InProgress => "in_progress",
        Done => "done",
        Retired => "retired",
    }
}

string_enum! {
    /// 知识检索模式。
    pub enum SearchMode {
        Bm25 => "bm25",
        Vector => "vector",
        Hybrid => "hybrid",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enums_roundtrip_as_lowercase_strings() {
        for risk in RiskLevel::ALL {
            assert_eq!(risk.as_str().parse::<RiskLevel>().unwrap(), *risk);
            assert_eq!(
                serde_json::to_string(risk).unwrap(),
                format!("\"{}\"", risk.as_str())
            );
        }
        for status in BehaviorStatus::ALL {
            assert_eq!(status.as_str().parse::<BehaviorStatus>().unwrap(), *status);
        }
        for mode in SearchMode::ALL {
            assert_eq!(mode.as_str().parse::<SearchMode>().unwrap(), *mode);
        }
        assert_eq!(
            "in_progress".parse::<BehaviorStatus>().unwrap(),
            BehaviorStatus::InProgress
        );
        assert_eq!(
            serde_json::to_string(&BehaviorStatus::InProgress).unwrap(),
            "\"in_progress\""
        );
    }

    #[test]
    fn invalid_enum_value_is_an_error() {
        let err = "catastrophic".parse::<RiskLevel>().unwrap_err();
        assert!(matches!(err, MemoryError::InvalidInput(_)));
        assert!(err.to_string().contains("low"));
    }

    #[test]
    fn coarse_type_routes_to_expected_category() {
        assert_eq!(
            CoarseType::Action.archive_category(),
            ArchiveCategory::ActionLogs
        );
        assert_eq!(
            CoarseType::Decision.archive_category(),
            ArchiveCategory::DecisionsReasoning
        );
        assert_eq!(
            CoarseType::Error.archive_category(),
            ArchiveCategory::ErrorsFixes
        );
        assert_eq!(
            CoarseType::Screenshot.archive_category(),
            ArchiveCategory::UiFacts
        );
        assert_eq!(
            CoarseType::Reasoning.archive_category(),
            ArchiveCategory::DecisionsReasoning
        );
        assert_eq!(
            CoarseType::State.archive_category(),
            ArchiveCategory::BehaviorTristate
        );
        assert_eq!(
            CoarseType::Unknown.archive_category(),
            ArchiveCategory::ActionLogs
        );
    }
}
