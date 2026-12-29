//! 派生知识的证据审计与显式隔离。
//!
//! 本模块不判断正文是否“过时”，只沿已有引用契约检查：知识 `evidence` 中
//! `kind == "episode"` 的引用所指事件是否仍为 Active。撤回、更正或缺失都是
//! 需要宿主复核的失效证据；实际软归档必须由显式调用触发，审计本身只读。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::episode::EpisodeStatus;
use crate::error::Result;
use crate::hub::MemoryHub;
use crate::lifecycle::LifecycleStatus;

/// 一条派生知识所引用的 Episode 证据为何不再有效。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DerivedEvidenceState {
    /// 来源事件已撤回。
    Retracted,
    /// 来源事件已被更正，由新事件替代。
    Superseded,
    /// 引用的来源事件不存在（悬空引用）。
    Missing,
}

/// 一条失效的 Episode 证据引用。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedEvidenceIssue {
    /// 被引用的 Episode ID（trim 后、按首次出现排序去重）。
    pub episode_id: String,
    /// 失效类别。
    pub state: DerivedEvidenceState,
    /// 若来源被更正，替代它的新 Episode ID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<String>,
}

/// 一条至少引用了一个失效 Episode 的知识文档。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DerivedMemoryImpact {
    /// 知识文档 ID。
    pub doc_id: String,
    /// 所属命名空间。
    pub namespace: String,
    /// 知识分类。
    pub category: String,
    /// 审计当时的生命周期状态；隔离前通常为 Active，隔离后为 Archived。
    pub status: LifecycleStatus,
    /// 该文档的失效证据引用，按 Episode ID 排序。
    pub evidence: Vec<DerivedEvidenceIssue>,
}

/// 一次只读的派生知识证据审计。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DerivedMemoryAudit {
    /// 扫描的知识文档总数（含归档）。
    pub scanned_documents: usize,
    /// 检查的 `kind == "episode"` 证据引用总数（含重复与仍然有效的引用）。
    pub episode_references_checked: usize,
    /// 仍有效的 Episode 引用数。
    pub active_references: usize,
    /// 至少引用了一个失效 Episode 的知识文档，按 `doc_id` 排序。
    pub affected: Vec<DerivedMemoryImpact>,
}

/// 显式隔离的结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DerivedQuarantineReport {
    /// 隔离动作开始前取得的审计快照。
    pub audit: DerivedMemoryAudit,
    /// 本次实际从 Active 软归档为 Archived 的文档 ID，按 `doc_id` 排序。
    pub quarantined: Vec<String>,
    /// 审计中已处于 Archived 的受影响文档数；它们保持不变。
    pub already_archived: usize,
}

impl MemoryHub {
    /// 只读审计所有知识文档的 Episode 证据链。
    ///
    /// 只检查 `evidence.kind == "episode"`：引用事件仍为 Active 计为有效；
    /// 已撤回 / 已更正或不存在的事件计为失效。无 Episode 证据的普通知识不受影响。
    /// 此方法不写盘、不改变任何知识、认证状态、生命周期或配额。
    pub fn audit_derived_memory(&self) -> DerivedMemoryAudit {
        let docs = self.knowledge.list(None);
        let scanned_documents = docs.len();
        let mut episode_references_checked = 0usize;
        let mut active_references = 0usize;
        let mut affected = Vec::new();
        for doc in docs.into_iter().filter(|doc| !doc.evidence.is_empty()) {
            let mut issues: BTreeMap<String, DerivedEvidenceIssue> = BTreeMap::new();
            for evidence in doc
                .evidence
                .iter()
                .filter(|evidence| evidence.kind == "episode")
            {
                episode_references_checked += 1;
                let episode_id = evidence.reference.trim();
                match self.episodes.get(episode_id) {
                    Some(episode) if episode.status == EpisodeStatus::Active => {
                        active_references += 1;
                    }
                    Some(episode) => {
                        let (state, superseded_by) = if episode.status == EpisodeStatus::Superseded
                        {
                            (
                                DerivedEvidenceState::Superseded,
                                episode.superseded_by.clone(),
                            )
                        } else {
                            (DerivedEvidenceState::Retracted, None)
                        };
                        issues.insert(
                            episode_id.to_string(),
                            DerivedEvidenceIssue {
                                episode_id: episode_id.to_string(),
                                state,
                                superseded_by,
                            },
                        );
                    }
                    None => {
                        issues.insert(
                            episode_id.to_string(),
                            DerivedEvidenceIssue {
                                episode_id: episode_id.to_string(),
                                state: DerivedEvidenceState::Missing,
                                superseded_by: None,
                            },
                        );
                    }
                }
            }
            if !issues.is_empty() {
                affected.push(DerivedMemoryImpact {
                    doc_id: doc.doc_id,
                    namespace: doc.namespace,
                    category: doc.category,
                    status: doc.status,
                    evidence: issues.into_values().collect(),
                });
            }
        }
        affected.sort_by(|left, right| left.doc_id.cmp(&right.doc_id));
        DerivedMemoryAudit {
            scanned_documents,
            episode_references_checked,
            active_references,
            affected,
        }
    }

    /// 显式把仍有失效 Episode 证据的 Active 知识软归档为隔离状态。
    ///
    /// 先重新审计；只有 `status == Active` 的受影响文档会被修改：保留正文、证据、
    /// 来源、verified、confidence 与重要度，只把 `status` 设为 Archived、`revision + 1`，
    /// 追加 `derived_evidence_invalidated` 变更记录。已归档的受影响文档不重复写入。
    /// 成功返回的报告包含动作前的审计快照。此方法是管理操作，不提供令牌作用域入口。
    ///
    /// 每个文档单独原子写；若中途 I/O / 配额失败会返回错误，先前已归档的文档不回滚。
    /// 进程可重试本方法，已归档项会被跳过，因此不会重复递增 revision。被隔离只意味着
    /// 默认检索 / 证据回忆不再取用它；没有删除证据，也没有撤销 verified 字段。
    pub fn quarantine_invalid_derived_memory(&mut self) -> Result<DerivedQuarantineReport> {
        self.ensure_usable()?;
        let audit = self.audit_derived_memory();
        let active_ids: Vec<String> = audit
            .affected
            .iter()
            .filter(|impact| impact.status == LifecycleStatus::Active)
            .map(|impact| impact.doc_id.clone())
            .collect();
        let already_archived = audit
            .affected
            .iter()
            .filter(|impact| impact.status != LifecycleStatus::Active)
            .count();
        if active_ids.is_empty() {
            return Ok(DerivedQuarantineReport {
                audit,
                quarantined: Vec::new(),
                already_archived,
            });
        }
        self.ensure_workspace_admission()?;
        for doc_id in &active_ids {
            self.knowledge.quarantine_invalid_derived(doc_id)?;
        }
        Ok(DerivedQuarantineReport {
            audit,
            quarantined: active_ids,
            already_archived,
        })
    }
}
