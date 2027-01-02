//! 访问控制：命名空间、能力令牌与访问审计（OS 方向的保护域）。
//!
//! 它在单个 workspace 的本地文件与单一写者模型上提供宿主内的能力隔离：
//!
//! - **命名空间**（[`NamespaceInfo`] 的持久注册表）：把同一个 workspace 的知识划分成互不越权的地址空间；
//!   新建文档必须写明命名空间，默认命名空间是 [`DEFAULT_NAMESPACE`]；
//! - **能力令牌**（capability）：宿主签发的随机不透明令牌，只携带被授予的权利与命名空间；
//!   磁盘上只保存令牌 secret 的 SHA-256 摘要，令牌可撤销、可过期；再次取出明文只能在签发时；
//! - **会话**（[`MemorySession`]）：以令牌身份操作知识层、事件层（Episode）与概念关系图的受限句柄。越权一律返回
//!   [`MemoryError::PermissionDenied`]，并尽力写入 `access/audit.log` 审计；
//! - **审计**：命名空间创建、令牌签发 / 撤销、拒绝访问记入追加写 JSONL。审计是旁路记录，不参与授权决策。
//!
//! 能力模型刻意保持简单、默认拒绝：
//!
//! | 权利 | 允许 | 说明 |
//! |---|---|---|
//! | `read` | `search` / `get` / `list` | `write` / `confirm` 也蕴含 `read` |
//! | `write` | `remember` / `update_metadata` / `reinforce` / `remove` / `record_episode` / `retract_episode` / `correct_episode` / `remove_episode` / `upsert_concept` / `relate` / `remove_concept` / `unrelate` | 含新建、覆盖、强化、撤回 / 更正、删除；不能写入 `verified=true`、`provenance=user` 或 `source=user-confirmed` |
//! | `confirm` | `confirm_knowledge`，以及写入上述确认字段 | 独立的升级确认权，不应随写入权默认下发 |
//!
//! 令牌是宿主（内核）签发的句柄，不是身份认证：库无法证明“谁在调用”，只能证明“调用方持有哪张令牌”。
//! 宿主必须像保管文件描述符一样保管令牌明文；`list_capabilities` 永远不回显 secret。
//!
//! 保护域覆盖**知识层、Episode 事件层与概念关系图**。staging / 上下文 / 快照 / 决策 / 行为不是能力令牌范围，
//! 只能通过未受限的 [`MemoryHub`] 访问；同一 workspace 仍只有一个持锁写者，令牌也不是多用户身份认证。

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fmt;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::batch::{BatchReport, BatchWrite};
use crate::episode::{
    Episode, EpisodeCorrection, EpisodeRequest, EpisodeSearchOptions, EpisodeSearchOutcome,
};
use crate::error::{MemoryError, Result};
use crate::graph::{
    AssociationOptions, AssociationResult, Concept, ConceptRequest, Relation, RelationRequest,
};
use crate::hub::MemoryHub;
use crate::knowledge::{
    KnowledgeDoc, KnowledgeUpdate, PassageHit, RememberRequest, RememberResult, SearchOptions,
    SearchOutcome,
};
use crate::model::Provenance;
use crate::util;

/// 默认命名空间：0.1.0 的既有知识全部归入这里，名字与旧行为保持兼容。
pub const DEFAULT_NAMESPACE: &str = "default";
/// 命名空间名最大字节长度。
pub const MAX_NAMESPACE_LEN: usize = 64;
/// 能力标签最大字符数。
pub const MAX_LABEL_CHARS: usize = 128;

const ACCESS_DIR: &str = "access";
const NAMESPACES_FILE: &str = "namespaces.json";
const CAPABILITIES_FILE: &str = "capabilities.json";
const AUDIT_FILE: &str = "audit.log";
const ACCESS_FILE_VERSION: u32 = 1;

/// 宿主签发能力时可授予的权利。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessRight {
    /// 读取：检索、按 ID 取、列出。`Write` 与 `Confirm` 也蕴含 `Read`。
    Read,
    /// 写入：新建、确认覆盖、更新元数据、删除。
    Write,
    /// 确认：把一条知识升级为已验证事实（`confirm_knowledge`）。
    Confirm,
}

impl AccessRight {
    /// 全部权利，按从弱到强的顺序。
    pub const ALL: [AccessRight; 3] = [AccessRight::Read, AccessRight::Write, AccessRight::Confirm];

    /// 规范字符串（CLI / JSON 共用）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Confirm => "confirm",
        }
    }

    /// 持有 `self` 是否满足 `requested`。`Write` / `Confirm` 蕴含 `Read`。
    pub fn allows(self, requested: AccessRight) -> bool {
        self == requested
            || (requested == AccessRight::Read
                && matches!(self, AccessRight::Write | AccessRight::Confirm))
    }
}

impl fmt::Display for AccessRight {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for AccessRight {
    type Err = MemoryError;

    fn from_str(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "read" => Ok(Self::Read),
            "write" => Ok(Self::Write),
            "confirm" => Ok(Self::Confirm),
            other => Err(MemoryError::InvalidInput(format!(
                "未知的访问权利: {other}（可选 read / write / confirm）"
            ))),
        }
    }
}

/// 校验命名空间名：1..=64 字节，首字符为小写字母或数字，其余为小写字母 / 数字 / `_` / `-` / `.`。
///
/// 只接受小写 ASCII，避免大小写不敏感文件系统或后续路径映射带来歧义。
pub fn validate_namespace_name(name: &str) -> Result<()> {
    if name.is_empty() {
        return Err(MemoryError::InvalidInput("命名空间名不能为空".into()));
    }
    if name.len() > MAX_NAMESPACE_LEN {
        return Err(MemoryError::InvalidInput(format!(
            "命名空间名长度不能超过 {MAX_NAMESPACE_LEN} 字节"
        )));
    }
    let bytes = name.as_bytes();
    if !bytes[0].is_ascii_lowercase() && !bytes[0].is_ascii_digit() {
        return Err(MemoryError::InvalidInput(format!(
            "命名空间名必须以小写字母或数字开头: {name}"
        )));
    }
    if !bytes.iter().all(|byte| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-' | b'.')
    }) {
        return Err(MemoryError::InvalidInput(format!(
            "命名空间名只能包含小写字母、数字、'_'、'-'、'.': {name}"
        )));
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct NamespaceRecord {
    created_at: String,
}

/// 命名空间及其当前知识条目数（由 [`MemoryHub::list_namespaces`] 统计）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NamespaceInfo {
    /// 名称。
    pub name: String,
    /// 注册时间（RFC 3339）。
    pub created_at: String,
    /// 当前归入该命名空间的知识条目数。
    pub docs: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct NamespacesFile {
    version: u32,
    namespaces: BTreeMap<String, NamespaceRecord>,
}

impl NamespacesFile {
    /// 结构之外的语义校验；doctor 与加载共用。
    pub(crate) fn validate(&self) -> std::result::Result<(), String> {
        if self.version != ACCESS_FILE_VERSION {
            return Err(format!("版本 {} 不受支持", self.version));
        }
        for name in self.namespaces.keys() {
            validate_namespace_name(name).map_err(|err| format!("非法命名空间名 {name}: {err}"))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct CapabilityRecord {
    token_id: String,
    secret_hash: String,
    label: String,
    rights: BTreeSet<AccessRight>,
    namespaces: BTreeSet<String>,
    created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    expires_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    revoked_at: Option<String>,
}

impl CapabilityRecord {
    fn to_info(&self, now: DateTime<Utc>) -> CapabilityInfo {
        CapabilityInfo {
            token_id: self.token_id.clone(),
            label: self.label.clone(),
            rights: self.rights.iter().copied().collect(),
            namespaces: self.namespaces.iter().cloned().collect(),
            created_at: self.created_at.clone(),
            expires_at: self.expires_at.clone(),
            revoked_at: self.revoked_at.clone(),
            active: self.revoked_at.is_none() && !is_expired(self.expires_at.as_deref(), now),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct CapabilitiesFile {
    version: u32,
    capabilities: BTreeMap<String, CapabilityRecord>,
}

impl CapabilitiesFile {
    /// 结构之外的语义校验；doctor 与加载共用。
    pub(crate) fn validate(&self) -> std::result::Result<(), String> {
        if self.version != ACCESS_FILE_VERSION {
            return Err(format!("版本 {} 不受支持", self.version));
        }
        for (token_id, record) in &self.capabilities {
            if token_id != &record.token_id {
                return Err(format!(
                    "令牌键 {token_id} 与内嵌 token_id {} 不一致",
                    record.token_id
                ));
            }
            if record.rights.is_empty() {
                return Err(format!("令牌 {token_id} 没有任何权利"));
            }
            if record.namespaces.is_empty() {
                return Err(format!("令牌 {token_id} 没有可访问的命名空间"));
            }
            for namespace in &record.namespaces {
                validate_namespace_name(namespace)
                    .map_err(|err| format!("令牌 {token_id} 的命名空间非法: {err}"))?;
            }
            if let Some(expires_at) = &record.expires_at {
                if DateTime::parse_from_rfc3339(expires_at).is_err() {
                    return Err(format!("令牌 {token_id} 的 expires_at 不是合法 RFC 3339"));
                }
            }
            if record.secret_hash.len() != 64
                || !record
                    .secret_hash
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit())
            {
                return Err(format!(
                    "令牌 {token_id} 的 secret_hash 不是 SHA-256 十六进制"
                ));
            }
        }
        Ok(())
    }
}

fn is_expired(expires_at: Option<&str>, now: DateTime<Utc>) -> bool {
    let Some(expires_at) = expires_at else {
        return false;
    };
    match DateTime::parse_from_rfc3339(expires_at) {
        Ok(deadline) => deadline.with_timezone(&Utc) <= now,
        // 解析不了的过期时间在加载时已被拒绝；这里按“已过期”fail-closed。
        Err(_) => true,
    }
}

/// 能力令牌的公开元数据；**不含 secret**。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CapabilityInfo {
    /// 公开令牌 ID（形如 `cap_0123456789ab`）。
    pub token_id: String,
    /// 宿主可读标签，如 `agent:researcher`。
    pub label: String,
    /// 被授予的权利。
    pub rights: Vec<AccessRight>,
    /// 令牌可访问的命名空间。
    pub namespaces: Vec<String>,
    /// 签发时间（RFC 3339）。
    pub created_at: String,
    /// 过期时间（RFC 3339）；`None` 表示不过期。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    /// 撤销时间（RFC 3339）；`None` 表示未撤销。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_at: Option<String>,
    /// 当前是否仍可用（未撤销且未过期）。
    pub active: bool,
}

/// 签发能力令牌的请求。
#[derive(Debug, Clone, Default)]
pub struct GrantRequest {
    /// 宿主可读标签（必填）。
    pub label: String,
    /// 授予的权利（至少一项）。
    pub rights: Vec<AccessRight>,
    /// 可访问的命名空间（至少一个，且必须已创建）。
    pub namespaces: Vec<String>,
    /// 可选的 RFC 3339 过期时间（必须晚于当前时间）。
    pub expires_at: Option<String>,
}

impl GrantRequest {
    /// 以标签创建空请求；权利与命名空间需要随后添加。
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            ..Self::default()
        }
    }

    /// 追加一项权利。
    pub fn right(mut self, right: AccessRight) -> Self {
        self.rights.push(right);
        self
    }

    /// 设置完整权利列表（覆盖此前设置）。
    pub fn rights<I: IntoIterator<Item = AccessRight>>(mut self, rights: I) -> Self {
        self.rights = rights.into_iter().collect();
        self
    }

    /// 追加一个命名空间。
    pub fn namespace(mut self, namespace: impl Into<String>) -> Self {
        self.namespaces.push(namespace.into());
        self
    }

    /// 设置完整命名空间列表（覆盖此前设置）。
    pub fn namespaces<I, S>(mut self, namespaces: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.namespaces = namespaces.into_iter().map(Into::into).collect();
        self
    }

    /// 设置过期时间（RFC 3339）。
    pub fn expires_at(mut self, expires_at: impl Into<String>) -> Self {
        self.expires_at = Some(expires_at.into());
        self
    }
}

/// 签发结果：`token` 明文只在这里出现一次。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrantedCapability {
    /// 交给调用方的完整令牌明文：`<token_id>.<secret>`。
    pub token: String,
    /// 公开元数据（不含 secret）。
    pub capability: CapabilityInfo,
}

/// 审计事件类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessAuditKind {
    /// 创建了命名空间。
    NamespaceCreated,
    /// 签发了能力令牌。
    CapabilityGranted,
    /// 撤销了能力令牌。
    CapabilityRevoked,
    /// 一次被拒绝的访问（无效 / 过期 / 已撤销令牌，或缺少权利 / 命名空间）。
    Denied,
}

/// `access/audit.log` 中的一行。**永远不包含令牌 secret。**
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AccessAuditEvent {
    /// 发生时间（RFC 3339）。
    pub at: String,
    /// 事件类型。
    pub kind: AccessAuditKind,
    /// 相关令牌的公开 ID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_id: Option<String>,
    /// 相关令牌的标签。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// 创建 / 签发的命名空间列表。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub namespaces: Vec<String>,
    /// 签发 / 尝试的权利列表。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rights: Vec<AccessRight>,
    /// 被拒绝的操作目标命名空间。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
    /// 被拒绝的操作目标文档。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doc_id: Option<String>,
    /// 人类可读说明。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// 解析令牌后得到的、已核验的上下文（crate 内部使用）。
#[derive(Debug, Clone)]
pub(crate) struct VerifiedCapability {
    pub(crate) token_id: String,
    pub(crate) label: String,
    pub(crate) rights: BTreeSet<AccessRight>,
    pub(crate) namespaces: BTreeSet<String>,
}

/// 访问控制状态的持久化存储（`<workspace>/access/`）。
pub(crate) struct AccessStore {
    dir: PathBuf,
    namespaces: BTreeMap<String, NamespaceRecord>,
    capabilities: BTreeMap<String, CapabilityRecord>,
    sync_jsonl_writes: bool,
}

impl AccessStore {
    /// 打开（或初始化）`access/`。命名空间注册表总是包含 [`DEFAULT_NAMESPACE`]。
    pub(crate) fn new(workspace: &Path, sync_jsonl_writes: bool) -> Result<Self> {
        let dir = workspace.join(ACCESS_DIR);
        fs::create_dir_all(&dir)?;
        let namespaces_path = dir.join(NAMESPACES_FILE);
        let namespaces: BTreeMap<String, NamespaceRecord> = match fs::read(&namespaces_path) {
            Ok(bytes) => {
                let file: NamespacesFile = serde_json::from_slice(&bytes).map_err(|err| {
                    MemoryError::Corrupt(format!("解析 {} 失败: {err}", namespaces_path.display()))
                })?;
                file.validate().map_err(|detail| {
                    MemoryError::Corrupt(format!("{}: {detail}", namespaces_path.display()))
                })?;
                file.namespaces
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
            Err(err) => return Err(err.into()),
        };

        let capabilities_path = dir.join(CAPABILITIES_FILE);
        let capabilities: BTreeMap<String, CapabilityRecord> = match fs::read(&capabilities_path) {
            Ok(bytes) => {
                let file: CapabilitiesFile = serde_json::from_slice(&bytes).map_err(|err| {
                    MemoryError::Corrupt(format!(
                        "解析 {} 失败: {err}",
                        capabilities_path.display()
                    ))
                })?;
                file.validate().map_err(|detail| {
                    MemoryError::Corrupt(format!("{}: {detail}", capabilities_path.display()))
                })?;
                file.capabilities
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
            Err(err) => return Err(err.into()),
        };

        let mut store = Self {
            dir,
            namespaces,
            capabilities,
            sync_jsonl_writes,
        };
        if !store.namespaces.contains_key(DEFAULT_NAMESPACE) {
            store.namespaces.insert(
                DEFAULT_NAMESPACE.to_string(),
                NamespaceRecord {
                    created_at: util::now_timestamp(),
                },
            );
            store.save_namespaces()?;
        }
        Ok(store)
    }

    fn namespaces_path(&self) -> PathBuf {
        self.dir.join(NAMESPACES_FILE)
    }

    fn capabilities_path(&self) -> PathBuf {
        self.dir.join(CAPABILITIES_FILE)
    }

    fn audit_path(&self) -> PathBuf {
        self.dir.join(AUDIT_FILE)
    }

    fn save_namespaces(&self) -> Result<()> {
        util::write_json_atomic(
            &self.namespaces_path(),
            &NamespacesFile {
                version: ACCESS_FILE_VERSION,
                namespaces: self.namespaces.clone(),
            },
        )
    }

    fn save_capabilities(&self) -> Result<()> {
        util::write_json_atomic(
            &self.capabilities_path(),
            &CapabilitiesFile {
                version: ACCESS_FILE_VERSION,
                capabilities: self.capabilities.clone(),
            },
        )
    }

    /// 命名空间名是否合法且已注册；否则返回 `InvalidInput`。
    pub(crate) fn require_namespace(&self, name: &str) -> Result<()> {
        validate_namespace_name(name)?;
        if self.namespaces.contains_key(name) {
            Ok(())
        } else {
            Err(MemoryError::InvalidInput(format!(
                "命名空间不存在: {name}；请先 create_namespace"
            )))
        }
    }

    /// 命名空间注册表（按名字排序）。
    pub(crate) fn list_namespaces(&self) -> Vec<NamespaceInfo> {
        self.namespaces
            .iter()
            .map(|(name, record)| NamespaceInfo {
                name: name.clone(),
                created_at: record.created_at.clone(),
                docs: 0,
            })
            .collect()
    }

    /// 新建命名空间。重复创建返回 `InvalidInput`。
    pub(crate) fn create_namespace(&mut self, name: &str, docs: usize) -> Result<NamespaceInfo> {
        validate_namespace_name(name)?;
        if self.namespaces.contains_key(name) {
            return Err(MemoryError::InvalidInput(format!("命名空间已存在: {name}")));
        }
        let record = NamespaceRecord {
            created_at: util::now_timestamp(),
        };
        self.namespaces.insert(name.to_string(), record.clone());
        if let Err(err) = self.save_namespaces() {
            self.namespaces.remove(name);
            return Err(err);
        }
        self.record(AccessAuditEvent {
            at: util::now_timestamp(),
            kind: AccessAuditKind::NamespaceCreated,
            token_id: None,
            label: None,
            namespaces: vec![name.to_string()],
            rights: Vec::new(),
            namespace: Some(name.to_string()),
            doc_id: None,
            detail: None,
        });
        Ok(NamespaceInfo {
            name: name.to_string(),
            created_at: record.created_at,
            docs,
        })
    }

    /// 签发能力令牌。secret 明文只出现在返回值里，持久化的是 SHA-256 摘要。
    pub(crate) fn grant(&mut self, request: GrantRequest) -> Result<GrantedCapability> {
        let label = request.label.trim().to_string();
        if label.is_empty() {
            return Err(MemoryError::InvalidInput("能力标签不能为空".into()));
        }
        if label.chars().count() > MAX_LABEL_CHARS {
            return Err(MemoryError::InvalidInput(format!(
                "能力标签不能超过 {MAX_LABEL_CHARS} 个字符"
            )));
        }
        let rights: BTreeSet<AccessRight> = request.rights.iter().copied().collect();
        if rights.is_empty() {
            return Err(MemoryError::InvalidInput(
                "至少需要授予一项权利（read / write / confirm）".into(),
            ));
        }
        let mut namespaces = BTreeSet::new();
        for namespace in &request.namespaces {
            validate_namespace_name(namespace)?;
            if !self.namespaces.contains_key(namespace) {
                return Err(MemoryError::InvalidInput(format!(
                    "命名空间不存在: {namespace}；请先 create_namespace"
                )));
            }
            namespaces.insert(namespace.clone());
        }
        if namespaces.is_empty() {
            return Err(MemoryError::InvalidInput("至少需要指定一个命名空间".into()));
        }
        let now = Utc::now();
        if let Some(expires_at) = &request.expires_at {
            let deadline = DateTime::parse_from_rfc3339(expires_at).map_err(|err| {
                MemoryError::InvalidInput(format!("expires_at 必须是合法的 RFC 3339 时间: {err}"))
            })?;
            if deadline.with_timezone(&Utc) <= now {
                return Err(MemoryError::InvalidInput(
                    "expires_at 必须晚于当前时间".into(),
                ));
            }
        }

        let token_id = loop {
            let candidate = format!("cap_{}", random_hex(6)?);
            if !self.capabilities.contains_key(&candidate) {
                break candidate;
            }
        };
        let secret = random_hex(32)?;
        let record = CapabilityRecord {
            token_id: token_id.clone(),
            secret_hash: util::sha256_hex(&secret),
            label: label.clone(),
            rights: rights.clone(),
            namespaces: namespaces.clone(),
            created_at: util::now_timestamp(),
            expires_at: request.expires_at.clone(),
            revoked_at: None,
        };
        let info = record.to_info(now);
        self.capabilities.insert(token_id.clone(), record);
        if let Err(err) = self.save_capabilities() {
            self.capabilities.remove(&token_id);
            return Err(err);
        }
        self.record(AccessAuditEvent {
            at: util::now_timestamp(),
            kind: AccessAuditKind::CapabilityGranted,
            token_id: Some(token_id.clone()),
            label: Some(label),
            namespaces: namespaces.iter().cloned().collect(),
            rights: rights.iter().copied().collect(),
            namespace: None,
            doc_id: None,
            detail: None,
        });
        Ok(GrantedCapability {
            token: format!("{token_id}.{secret}"),
            capability: info,
        })
    }

    /// 撤销能力令牌；不存在返回 `Ok(false)`，已撤销则幂等返回 `Ok(true)`。
    pub(crate) fn revoke(&mut self, token_id: &str) -> Result<bool> {
        let Some(record) = self.capabilities.get(token_id) else {
            return Ok(false);
        };
        if record.revoked_at.is_some() {
            return Ok(true);
        }
        let revoked_at = util::now_timestamp();
        let previous = record.revoked_at.clone();
        if let Some(record) = self.capabilities.get_mut(token_id) {
            record.revoked_at = Some(revoked_at.clone());
        }
        if let Err(err) = self.save_capabilities() {
            if let Some(record) = self.capabilities.get_mut(token_id) {
                record.revoked_at = previous;
            }
            return Err(err);
        }
        let label = self
            .capabilities
            .get(token_id)
            .map(|record| record.label.clone());
        self.record(AccessAuditEvent {
            at: revoked_at,
            kind: AccessAuditKind::CapabilityRevoked,
            token_id: Some(token_id.to_string()),
            label,
            namespaces: Vec::new(),
            rights: Vec::new(),
            namespace: None,
            doc_id: None,
            detail: None,
        });
        Ok(true)
    }

    /// 列出所有能力令牌的公开元数据（不含 secret）。
    pub(crate) fn list_capabilities(&self) -> Vec<CapabilityInfo> {
        let now = Utc::now();
        self.capabilities
            .values()
            .map(|record| record.to_info(now))
            .collect()
    }

    /// 核验令牌明文并返回受限上下文；任何失败都记一条 `denied` 审计。
    pub(crate) fn authenticate(&self, token: &str) -> Result<VerifiedCapability> {
        let Some((token_id, secret)) = token.split_once('.') else {
            self.deny(token_id_or_unknown(token), "invalid_token");
            return Err(MemoryError::PermissionDenied("能力令牌格式无效".into()));
        };
        let Some(record) = self.capabilities.get(token_id) else {
            self.deny(token_id, "invalid_token");
            return Err(MemoryError::PermissionDenied("能力令牌无效".into()));
        };
        let presented = util::sha256_hex(secret.as_bytes());
        if !constant_time_eq(presented.as_bytes(), record.secret_hash.as_bytes()) {
            self.deny(token_id, "invalid_token");
            return Err(MemoryError::PermissionDenied("能力令牌无效".into()));
        }
        if record.revoked_at.is_some() {
            self.deny(token_id, "revoked");
            return Err(MemoryError::PermissionDenied(format!(
                "能力令牌已撤销: {token_id}"
            )));
        }
        if is_expired(record.expires_at.as_deref(), Utc::now()) {
            self.deny(token_id, "expired");
            return Err(MemoryError::PermissionDenied(format!(
                "能力令牌已过期: {token_id}"
            )));
        }
        Ok(VerifiedCapability {
            token_id: record.token_id.clone(),
            label: record.label.clone(),
            rights: record.rights.clone(),
            namespaces: record.namespaces.clone(),
        })
    }

    /// 对已经建立的会话再次检查令牌仍是当前有效的；撤销或过期立即拒绝并记审计。
    pub(crate) fn ensure_active(&self, capability: &VerifiedCapability) -> Result<()> {
        let Some(record) = self.capabilities.get(&capability.token_id) else {
            self.deny(&capability.token_id, "invalid_token");
            return Err(MemoryError::PermissionDenied(
                "能力令牌已不存在".to_string(),
            ));
        };
        if record.revoked_at.is_some() {
            self.deny(&capability.token_id, "revoked");
            return Err(MemoryError::PermissionDenied(format!(
                "能力令牌已撤销: {}",
                capability.token_id
            )));
        }
        if is_expired(record.expires_at.as_deref(), Utc::now()) {
            self.deny(&capability.token_id, "expired");
            return Err(MemoryError::PermissionDenied(format!(
                "能力令牌已过期: {}",
                capability.token_id
            )));
        }
        Ok(())
    }

    /// 记录一次越权尝试（旁路审计，失败不影响拒绝语义）。
    pub(crate) fn record_denied(
        &self,
        capability: &VerifiedCapability,
        right: AccessRight,
        namespace: &str,
        doc_id: Option<&str>,
        detail: &str,
    ) {
        self.record(AccessAuditEvent {
            at: util::now_timestamp(),
            kind: AccessAuditKind::Denied,
            token_id: Some(capability.token_id.clone()),
            label: Some(capability.label.clone()),
            namespaces: Vec::new(),
            rights: vec![right],
            namespace: Some(namespace.to_string()),
            doc_id: doc_id.map(str::to_string),
            detail: Some(detail.to_string()),
        });
    }

    fn deny(&self, token_id: &str, detail: &str) {
        self.record(AccessAuditEvent {
            at: util::now_timestamp(),
            kind: AccessAuditKind::Denied,
            token_id: Some(token_id.to_string()),
            label: None,
            namespaces: Vec::new(),
            rights: Vec::new(),
            namespace: None,
            doc_id: None,
            detail: Some(detail.to_string()),
        });
    }

    /// 尽力追加一条审计事件；审计 I/O 失败不会改变授权结果。
    fn record(&self, event: AccessAuditEvent) {
        let Ok(line) = serde_json::to_string(&event) else {
            return;
        };
        let appended = if self.sync_jsonl_writes {
            util::append_json_lines_durable(&self.audit_path(), &[line])
        } else {
            util::append_json_lines(&self.audit_path(), &[line])
        };
        // 审计是尽力落盘；即使同步失败也不能改变授权结果。
        let _ = appended;
    }

    /// 流式访问审计事件；坏行跳过（`doctor` 会报出），不把整个日志读进内存。
    fn visit_audit_events(&self, mut visit: impl FnMut(AccessAuditEvent)) -> Result<()> {
        let path = self.audit_path();
        let file = match fs::File::open(&path) {
            Ok(file) => file,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(err.into()),
        };
        let mut reader = BufReader::new(file);
        let mut line = Vec::new();
        loop {
            line.clear();
            if reader.read_until(b'\n', &mut line)? == 0 {
                break;
            }
            let line = line.strip_suffix(b"\n").unwrap_or(&line);
            if line.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            if let Ok(event) = serde_json::from_slice::<AccessAuditEvent>(line) {
                visit(event);
            }
        }
        Ok(())
    }

    /// 读取全部审计事件；坏行跳过（`doctor` 会报出）。
    pub(crate) fn read_audit(&self) -> Result<Vec<AccessAuditEvent>> {
        let mut events = Vec::new();
        self.visit_audit_events(|event| events.push(event))?;
        Ok(events)
    }

    /// 只保留最后 `limit` 条有效事件，读取内存不随整个追加日志增长。
    pub(crate) fn read_audit_tail(&self, limit: usize) -> Result<Vec<AccessAuditEvent>> {
        let mut events = VecDeque::new();
        self.visit_audit_events(|event| {
            if limit == 0 {
                return;
            }
            if events.len() == limit {
                events.pop_front();
            }
            events.push_back(event);
        })?;
        Ok(events.into_iter().collect())
    }

    fn count_audit_events(&self) -> Result<usize> {
        let mut count = 0usize;
        self.visit_audit_events(|_| count += 1)?;
        Ok(count)
    }

    /// 定向擦除的隐私后备：审计自由文本含目标标识时整份删除审计日志并返回清除事件行数。
    /// 不改变命名空间 / 令牌状态，不缓存审计文本；后续事件重新创建日志。
    pub(crate) fn clear_audit_if_contains(&self, identifier: &str) -> Result<usize> {
        let path = self.audit_path();
        match crate::erasure::file_contains_identifier(&path, identifier) {
            Ok(true) => {}
            Ok(false) => return Ok(0),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(0),
            Err(err) => return Err(err.into()),
        }
        let events = self.count_audit_events()?;
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
        Ok(events)
    }

    /// 知识层重置（`clear_all`）后命名空间与能力保持有效：保护配置不是业务数据。
    pub(crate) fn counts(&self) -> (usize, usize) {
        let active = self
            .capabilities
            .values()
            .filter(|record| {
                record.revoked_at.is_none() && !is_expired(record.expires_at.as_deref(), Utc::now())
            })
            .count();
        (self.namespaces.len(), active)
    }
}

fn token_id_or_unknown(token: &str) -> &str {
    match token.split_once('.') {
        Some((token_id, _)) => token_id,
        None => "unknown",
    }
}

fn random_hex(bytes: usize) -> Result<String> {
    let mut buffer = vec![0u8; bytes];
    getrandom::getrandom(&mut buffer).map_err(|err| {
        MemoryError::Io(std::io::Error::other(format!(
            "系统随机数不可用，无法签发能力令牌: {err}"
        )))
    })?;
    let mut out = String::with_capacity(bytes * 2);
    for byte in buffer {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    Ok(out)
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        difference |= a ^ b;
    }
    difference == 0
}

/// 一个以能力令牌身份操作知识层的受限会话。
///
/// 由 [`MemoryHub::session`] 创建；生命周期内借用 `MemoryHub`。所有权柄都先做能力检查，
/// 越权返回 `PermissionDenied` 而不是空结果。宿主直接调用 `MemoryHub` 的方法不受此限制。
pub struct MemorySession<'a> {
    hub: &'a mut MemoryHub,
    capability: VerifiedCapability,
}

impl<'a> MemorySession<'a> {
    pub(crate) fn new(hub: &'a mut MemoryHub, capability: VerifiedCapability) -> Self {
        Self { hub, capability }
    }

    /// 令牌的公开 ID。
    pub fn token_id(&self) -> &str {
        &self.capability.token_id
    }

    /// 令牌标签。
    pub fn label(&self) -> &str {
        &self.capability.label
    }

    /// 令牌持有的权利（按强弱顺序）。
    pub fn rights(&self) -> Vec<AccessRight> {
        self.capability.rights.iter().copied().collect()
    }

    /// 令牌可访问的命名空间。
    pub fn namespaces(&self) -> Vec<String> {
        self.capability.namespaces.iter().cloned().collect()
    }

    /// 会话不是一次性权利快照：每次操作都重新确认能力仍有效（尤其不能跨过 expires_at）。
    fn ensure_active(&self) -> Result<()> {
        self.hub.access.ensure_active(&self.capability)
    }

    /// 所有变更在读取目标 / 接受 `removed:false` 之前先服从 hub 的 fail-stop。
    fn ensure_mutation_usable(&self) -> Result<()> {
        self.ensure_active()?;
        self.hub.ensure_usable()
    }

    /// 已知 ID 属于令牌范围外的命名空间时按越权拒绝；错误正文不包含隐藏命名空间名。
    fn check_hidden_doc_id(&mut self, namespace: &str, doc_id: Option<&str>) -> Result<()> {
        let Some(doc_id) = doc_id else {
            return Ok(());
        };
        let owner = self
            .hub
            .knowledge
            .get(doc_id)
            .map(|doc| doc.namespace.clone());
        if let Some(owner) = owner.filter(|owner| owner != namespace) {
            self.check(AccessRight::Write, &owner, Some(doc_id))?;
        }
        Ok(())
    }

    /// Episode ID 与 `caused_by` 的全局唯一索引也可能指向隐藏命名空间。
    fn check_hidden_episode_references(
        &mut self,
        request: &EpisodeRequest,
        namespace: &str,
    ) -> Result<()> {
        if let Some(episode_id) = request
            .episode_id
            .as_deref()
            .map(str::trim)
            .filter(|episode_id| !episode_id.is_empty())
        {
            let owner = self
                .hub
                .episodes
                .get(episode_id)
                .map(|episode| episode.namespace.clone());
            if let Some(owner) = owner.filter(|owner| owner != namespace) {
                self.check(AccessRight::Write, &owner, Some(episode_id))?;
            }
        }
        for cause in &request.caused_by {
            let cause = cause.trim();
            let owner = self
                .hub
                .episodes
                .get(cause)
                .map(|episode| episode.namespace.clone());
            if let Some(owner) = owner.filter(|owner| owner != namespace) {
                self.check(AccessRight::Read, &owner, Some(cause))?;
            }
        }
        Ok(())
    }

    /// 概念 ID 全 workspace 唯一；隐藏占用不能通过核心的跨命名空间 `InvalidInput` 暴露。
    fn check_hidden_concept_id(&mut self, namespace: &str, concept_id: &str) -> Result<()> {
        let concept_id = concept_id.trim();
        let owner = self
            .hub
            .graph
            .get_concept(concept_id)
            .map(|concept| concept.namespace.clone());
        if let Some(owner) = owner.filter(|owner| owner != namespace) {
            self.check(AccessRight::Write, &owner, Some(concept_id))?;
        }
        Ok(())
    }

    /// 写入被保留的信任字段需要 `confirm`；普通 metadata / 未验证模型写入仍只需要 `write`。
    fn require_confirm_fields(
        &mut self,
        namespace: &str,
        doc_id: Option<&str>,
        verified: Option<bool>,
        provenance: Option<Provenance>,
        source: Option<&str>,
    ) -> Result<()> {
        let claims_confirmation = verified == Some(true)
            || provenance == Some(Provenance::User)
            || source.is_some_and(|value| value.trim() == "user-confirmed");
        if claims_confirmation {
            self.check(AccessRight::Confirm, namespace, doc_id)?;
        }
        Ok(())
    }

    fn check(&mut self, right: AccessRight, namespace: &str, doc_id: Option<&str>) -> Result<()> {
        self.ensure_active()?;
        let in_scope = self.capability.namespaces.contains(namespace);
        let holds_right = self.capability.rights.iter().any(|held| held.allows(right));
        if in_scope && holds_right {
            return Ok(());
        }
        let detail = if !in_scope {
            "namespace_not_granted"
        } else {
            "right_not_granted"
        };
        self.hub
            .access
            .record_denied(&self.capability, right, namespace, doc_id, detail);
        let message = if in_scope {
            format!(
                "令牌 {} 在命名空间 {namespace} 上不具备 {right} 权利",
                self.capability.token_id
            )
        } else {
            format!(
                "令牌 {} 无权访问目标资源（{}）",
                self.capability.token_id, right
            )
        };
        Err(MemoryError::PermissionDenied(message))
    }

    /// 写入一条知识；需要目标命名空间的 `write` 权利。
    ///
    /// 请求设置 `verified=true`、`provenance=user` 或 `source=user-confirmed` 时还需要 `confirm`；
    /// 只有 `write` 时仍可写普通模型 / authored 记录，但不能自行声明为用户已验证。
    pub fn remember(&mut self, request: RememberRequest) -> Result<RememberResult> {
        self.ensure_mutation_usable()?;
        let namespace = request.namespace.clone();
        self.check(AccessRight::Write, &namespace, request.doc_id.as_deref())?;
        self.require_confirm_fields(
            &namespace,
            request.doc_id.as_deref(),
            Some(request.verified),
            Some(request.provenance),
            Some(&request.source),
        )?;
        self.check_hidden_doc_id(&namespace, request.doc_id.as_deref())?;
        self.hub.access.require_namespace(&namespace)?;
        self.hub.ensure_workspace_admission()?;
        self.hub.knowledge.remember(request)
    }

    /// 检索知识：只返回令牌可读命名空间的结果，并在 `hidden` 中报告因无权访问而被排除的命中数。
    pub fn search(&mut self, query: &str, options: &SearchOptions) -> Result<SearchOutcome> {
        self.ensure_active()?;
        if let Some(namespace) = &options.namespace {
            self.check(AccessRight::Read, namespace, None)?;
        }
        let readable = self.capability.namespaces.clone();
        self.hub
            .knowledge
            .search_scoped(query, options, Some(&readable))
    }

    /// 在令牌可读命名空间内，按 token 预算组织知识、passage、Episode 与图关联证据。
    ///
    /// 只读、不写盘、不调用模型。指定 `options.namespace` 时先检查该命名空间的 `read` 权利；
    /// 未指定时只对令牌授权集合内对象生成候选，不返回隐藏计数或隐藏正文。
    pub fn recall_evidence(
        &mut self,
        query: &str,
        options: &crate::recall::EvidenceOptions,
    ) -> Result<crate::recall::EvidencePack> {
        self.ensure_active()?;
        if let Some(namespace) = &options.namespace {
            self.check(AccessRight::Read, namespace, None)?;
        }
        let readable = self.capability.namespaces.clone();
        crate::recall::recall_evidence_scoped(self.hub, query, options, Some(&readable))
    }

    /// 在令牌可读命名空间内，用宿主提供的 tokenizer 计数后组织预算受限的证据包。
    ///
    /// 权限、隐藏计数与错误语义和 [`Self::recall_evidence`] 相同；仅把正文预算计数
    /// 换成 `token_counter`。计数器错误会终止回忆，不会退回估算或返回半包。
    pub fn recall_evidence_with_token_counter<F>(
        &mut self,
        query: &str,
        options: &crate::recall::EvidenceOptions,
        token_counter: F,
    ) -> Result<crate::recall::EvidencePack>
    where
        F: FnMut(&str) -> Result<usize>,
    {
        self.ensure_active()?;
        if let Some(namespace) = &options.namespace {
            self.check(AccessRight::Read, namespace, None)?;
        }
        let readable = self.capability.namespaces.clone();
        crate::recall::recall_evidence_with_token_counter_scoped(
            self.hub,
            query,
            options,
            Some(&readable),
            token_counter,
        )
    }

    /// 在本会话可读命名空间内融合原始查询与宿主生成的查询变体。
    ///
    /// 每个变体都经过同一个能力边界，结果按文档 / Episode 去重并统一使用一次预算；不会因某条变体
    /// 命中而获得隐藏命名空间或额外预算。权限检查与计数器／原始查询的语义同 [`Self::recall_evidence`]。
    pub fn recall_evidence_with_query_variants(
        &mut self,
        query: &str,
        variants: &[String],
        options: &crate::recall::EvidenceOptions,
    ) -> Result<crate::recall::EvidencePack> {
        self.ensure_active()?;
        if let Some(namespace) = &options.namespace {
            self.check(AccessRight::Read, namespace, None)?;
        }
        let readable = self.capability.namespaces.clone();
        crate::recall::recall_evidence_with_query_variants_scoped(
            self.hub,
            query,
            variants,
            options,
            Some(&readable),
        )
    }

    /// 在本会话可读命名空间内，用宿主 tokenizer 计数并融合原始查询与多个查询变体。
    ///
    /// 每个不同查询都经过同一能力边界，正文计数与最终预算均来自 `token_counter`；错误原样传播。
    /// 不会因为某个变体命中隐藏命名空间或获得额外预算，也不会退回估算。
    pub fn recall_evidence_with_query_variants_and_token_counter<F>(
        &mut self,
        query: &str,
        variants: &[String],
        options: &crate::recall::EvidenceOptions,
        token_counter: F,
    ) -> Result<crate::recall::EvidencePack>
    where
        F: FnMut(&str) -> Result<usize>,
    {
        self.ensure_active()?;
        if let Some(namespace) = &options.namespace {
            self.check(AccessRight::Read, namespace, None)?;
        }
        let readable = self.capability.namespaces.clone();
        crate::recall::recall_evidence_with_query_variants_and_token_counter_scoped(
            self.hub,
            query,
            variants,
            options,
            Some(&readable),
            token_counter,
        )
    }

    /// 把本会话取得的证据包渲染成模型可读文本，并为图关联解析可读名称与关系。
    ///
    /// 只解析证据包中位于本会话可读命名空间的概念与关系，不扩大命名空间权限，也不写盘。会话失效时拒绝。
    /// 即使传入手工构造或反序列化的证据包，隐藏命名空间的名称、关系、权重与备注也不会被解析。
    /// 展示文本不计入 token 预算，宿主仍须另留提示包装与输出余量。
    pub fn render_evidence_for_model(
        &mut self,
        pack: &crate::recall::EvidencePack,
    ) -> Result<String> {
        self.ensure_active()?;
        Ok(self
            .hub
            .render_evidence_for_model_scoped(pack, Some(&self.capability.namespaces)))
    }

    /// 长文档固定字符窗口的词面 passage 检索；只在令牌可读命名空间内返回窗口，不返回 hidden 计数。
    /// 仅支持 BM25、不使用向量；结果与窗口词频索引在内存中各自有界，容量由 `search_cache_entries` 控制。
    /// 只读加载已有有效持久索引、不写盘；不返回 hidden 计数。
    pub fn search_passages(
        &mut self,
        query: &str,
        options: &SearchOptions,
        passage_chars: usize,
        overlap_chars: usize,
    ) -> Result<Vec<PassageHit>> {
        self.ensure_active()?;
        if let Some(namespace) = &options.namespace {
            self.check(AccessRight::Read, namespace, None)?;
        }
        let readable = self.capability.namespaces.clone();
        self.hub.knowledge.search_passages_scoped(
            query,
            options,
            Some(&readable),
            passage_chars,
            overlap_chars,
        )
    }

    /// 按 ID 取一条知识；目标不在令牌可读范围时返回 `PermissionDenied`。
    pub fn get(&mut self, doc_id: &str) -> Result<Option<KnowledgeDoc>> {
        self.ensure_active()?;
        let Some(doc) = self.hub.knowledge.get(doc_id).cloned() else {
            return Ok(None);
        };
        self.check(AccessRight::Read, &doc.namespace, Some(doc_id))?;
        Ok(Some(doc))
    }

    /// 列出令牌可读命名空间内的知识（可按分类过滤）；会话失效或撤销时返回权限错误。
    pub fn try_list(&self, category: Option<&str>) -> Result<Vec<KnowledgeDoc>> {
        self.ensure_active()?;
        Ok(self
            .hub
            .knowledge
            .list(category)
            .into_iter()
            .filter(|doc| self.capability.namespaces.contains(&doc.namespace))
            .collect())
    }

    /// 列出令牌可读命名空间内的知识；兼容旧签名，失效／撤销会话返回空表，不能与真实空表区分。
    /// 需要可靠区分时使用 [`Self::try_list`]。
    pub fn list(&self, category: Option<&str>) -> Vec<KnowledgeDoc> {
        self.try_list(category).unwrap_or_default()
    }

    /// 确认一条知识；需要目标命名空间的 `confirm` 权利。
    pub fn confirm(&mut self, doc_id: &str) -> Result<KnowledgeDoc> {
        self.ensure_mutation_usable()?;
        let doc = self
            .hub
            .knowledge
            .get(doc_id)
            .cloned()
            .ok_or_else(|| MemoryError::NotFound(format!("知识条目不存在: {doc_id}")))?;
        self.check(AccessRight::Confirm, &doc.namespace, Some(doc_id))?;
        self.hub.ensure_workspace_admission()?;
        self.hub.knowledge.confirm(doc_id)
    }

    /// 更新一条知识的元数据；需要目标命名空间的 `write` 权利。
    ///
    /// 把 `verified` 设为 `true`、把 `provenance` 设为 `user` 或把 `source` 设为 `user-confirmed`
    /// 时还需要 `confirm`；普通标签、来源等更新只需要 `write`。
    pub fn update_metadata(
        &mut self,
        doc_id: &str,
        update: KnowledgeUpdate,
    ) -> Result<KnowledgeDoc> {
        self.ensure_mutation_usable()?;
        let doc = self
            .hub
            .knowledge
            .get(doc_id)
            .cloned()
            .ok_or_else(|| MemoryError::NotFound(format!("知识条目不存在: {doc_id}")))?;
        self.check(AccessRight::Write, &doc.namespace, Some(doc_id))?;
        self.require_confirm_fields(
            &doc.namespace,
            Some(doc_id),
            update.verified,
            update.provenance,
            update.source.as_deref(),
        )?;
        self.hub.ensure_workspace_admission()?;
        self.hub.knowledge.update_metadata(doc_id, update)
    }

    /// 再次使用 / 接触一条知识（使用反馈）：重要度 +1、刷新锚点、已归档则复活。
    ///
    /// 需要**该文档所在命名空间**的 `write` 权利；反馈只记在文档自身（其命名空间）上，
    /// 不会被记到调用者碰巧拥有的另一个命名空间。
    pub fn reinforce(&mut self, doc_id: &str, now: i64) -> Result<KnowledgeDoc> {
        self.ensure_mutation_usable()?;
        let doc = self
            .hub
            .knowledge
            .get(doc_id)
            .cloned()
            .ok_or_else(|| MemoryError::NotFound(format!("知识条目不存在: {doc_id}")))?;
        self.check(AccessRight::Write, &doc.namespace, Some(doc_id))?;
        self.hub.ensure_workspace_admission()?;
        self.hub.knowledge.reinforce(doc_id, now)
    }

    /// 删除一条知识；需要目标命名空间的 `write` 权利。不存在返回 `Ok(false)`。
    pub fn remove(&mut self, doc_id: &str) -> Result<bool> {
        self.ensure_mutation_usable()?;
        let Some(doc) = self.hub.knowledge.get(doc_id).cloned() else {
            return Ok(false);
        };
        self.check(AccessRight::Write, &doc.namespace, Some(doc_id))?;
        self.hub.knowledge.remove(doc_id)
    }

    /// 记录一条 Episode；需要目标命名空间的 `write` 权利。
    pub fn record_episode(&mut self, request: EpisodeRequest) -> Result<Episode> {
        self.ensure_mutation_usable()?;
        let namespace = request.namespace.clone();
        self.check(
            AccessRight::Write,
            &namespace,
            request.episode_id.as_deref(),
        )?;
        self.check_hidden_episode_references(&request, &namespace)?;
        self.hub.access.require_namespace(&namespace)?;
        self.hub.ensure_workspace_admission()?;
        self.hub.episodes.record(request)
    }

    /// 按 ID 取一条 Episode；目标不在令牌可读范围时返回 `PermissionDenied`。
    pub fn get_episode(&mut self, episode_id: &str) -> Result<Option<Episode>> {
        self.ensure_active()?;
        let Some(episode) = self.hub.episodes.get(episode_id).cloned() else {
            return Ok(None);
        };
        self.check(AccessRight::Read, &episode.namespace, Some(episode_id))?;
        Ok(Some(episode))
    }

    /// 列出令牌可读命名空间内的 Episode（包含撤回 / 更正的旧事件）；会话失效或撤销时返回权限错误。
    pub fn try_list_episodes(&self) -> Result<Vec<Episode>> {
        self.ensure_active()?;
        Ok(self
            .hub
            .episodes
            .list(None)
            .into_iter()
            .filter(|episode| self.capability.namespaces.contains(&episode.namespace))
            .collect())
    }

    /// 列出令牌可读命名空间内的 Episode；兼容旧签名，失效／撤销会话返回空表。可靠区分用 [`Self::try_list_episodes`]。
    pub fn list_episodes(&self) -> Vec<Episode> {
        self.try_list_episodes().unwrap_or_default()
    }

    /// 检索 Episode：只返回令牌可读命名空间的命中，并在 `hidden` 中报告未授权命名空间里本应命中的数量。
    pub fn search_episodes(
        &mut self,
        query: &str,
        options: &EpisodeSearchOptions,
    ) -> Result<EpisodeSearchOutcome> {
        self.ensure_active()?;
        if let Some(namespace) = &options.namespace {
            self.check(AccessRight::Read, namespace, None)?;
        }
        let readable = self.capability.namespaces.clone();
        self.hub
            .episodes
            .search_scoped(query, options, Some(&readable))
    }

    /// 撤回一条 Episode（保留原文）；需要该事件所在命名空间的 `write` 权利。
    pub fn retract_episode(
        &mut self,
        episode_id: &str,
        reason: &str,
        at: i64,
    ) -> Result<EpisodeCorrection> {
        self.ensure_mutation_usable()?;
        let episode = self
            .hub
            .episodes
            .get(episode_id)
            .cloned()
            .ok_or_else(|| MemoryError::NotFound(format!("Episode 不存在: {episode_id}")))?;
        self.check(AccessRight::Write, &episode.namespace, Some(episode_id))?;
        self.hub.ensure_workspace_admission()?;
        self.hub.episodes.retract(episode_id, reason, at)
    }

    /// 用新 Episode 更正旧 Episode；需要旧事件所在命名空间的 `write` 权利。
    pub fn correct_episode(
        &mut self,
        episode_id: &str,
        replacement: EpisodeRequest,
        reason: &str,
        at: i64,
    ) -> Result<EpisodeCorrection> {
        self.ensure_mutation_usable()?;
        let episode = self
            .hub
            .episodes
            .get(episode_id)
            .cloned()
            .ok_or_else(|| MemoryError::NotFound(format!("Episode 不存在: {episode_id}")))?;
        self.check(AccessRight::Write, &episode.namespace, Some(episode_id))?;
        self.check_hidden_episode_references(&replacement, &episode.namespace)?;
        self.hub.ensure_workspace_admission()?;
        self.hub
            .episodes
            .correct(episode_id, replacement, reason, at)
    }

    /// 删除一条 Episode；需要该事件所在命名空间的 `write` 权利。不存在返回 `Ok(false)`。
    pub fn remove_episode(&mut self, episode_id: &str) -> Result<bool> {
        self.ensure_mutation_usable()?;
        let Some(episode) = self.hub.episodes.get(episode_id).cloned() else {
            return Ok(false);
        };
        self.check(AccessRight::Write, &episode.namespace, Some(episode_id))?;
        self.hub.episodes.remove(episode_id)
    }

    /// 在一个核心批事务中写入 / 删除知识、Episode 或概念关系图，并先逐项校验令牌的 `write` 权利。
    ///
    /// 预检覆盖每一项目标：`Remember` / `RecordEpisode` 按请求的命名空间与 ID 检查 `write` 并要求命名空间存在；
    /// `RemoveKnowledge` / `RemoveEpisode` 对“批开始前已存在”的目标按其实际命名空间检查，目标不存在时与单条
    /// `remove*` 一样是成功的 `removed:false`，不要求权限。只有全部预检通过才会调用核心 [`MemoryHub::write_batch`]，
    /// 因此权限拒绝不会产生部分写入；之后仍享受整批回滚、配额与长度限制。`max_batch_operations` 等核心校验在
    /// 预检之后由 `write_batch` 执行。空批只检查会话仍有效与 hub 可用，不检查逐项权限，也不落盘。
    ///
    /// 图操作按批次顺序做虚拟视图预检：`UpsertConcept` 按目标命名空间检查 `write` 并要求命名空间存在；
    /// `Relate` 按起点概念（批开始前或本批此前 `UpsertConcept`）所在命名空间检查 `write`；`RemoveConcept` 对
    /// 此前可见的概念按实际命名空间检查，不存在时不做权限检查；`Unrelate` 对当前已存在的关系按其命名空间检查，
    /// 缺失或被本批先前操作移除的关系不需要权限。后续图操作能看到本批此前的新增 / 删除（例如先 upsert 概念再 relate，
    /// 或先 remove 概念后同 ID upsert 视为重新创建）；若预检放行后核心仍因图语义失败（如端点缺失 / 自环 / 跨命名空间、
    /// 非法名称），同样整批回滚。`write` 权利包含删除，不需要 `confirm`。
    pub fn write_batch(&mut self, writes: Vec<BatchWrite>) -> Result<BatchReport> {
        self.ensure_mutation_usable()?;
        // 仅记录批内图概念可见性的覆盖：Some(namespace) = 本批此前 upsert，None = 本批此前 remove。
        // 关系无需单独覆盖：先前 Relate 若能创建，其起点命名空间的写权利已经预检通过；缺失关系删除为 false。
        let mut concept_scopes: HashMap<String, Option<String>> = HashMap::new();
        for write in &writes {
            match write {
                BatchWrite::Remember(request) => {
                    self.check(
                        AccessRight::Write,
                        &request.namespace,
                        request.doc_id.as_deref(),
                    )?;
                    self.require_confirm_fields(
                        &request.namespace,
                        request.doc_id.as_deref(),
                        Some(request.verified),
                        Some(request.provenance),
                        Some(&request.source),
                    )?;
                    self.check_hidden_doc_id(&request.namespace, request.doc_id.as_deref())?;
                    self.hub.access.require_namespace(&request.namespace)?;
                }
                BatchWrite::RecordEpisode(request) => {
                    self.check(
                        AccessRight::Write,
                        &request.namespace,
                        request.episode_id.as_deref(),
                    )?;
                    self.check_hidden_episode_references(request, &request.namespace)?;
                    self.hub.access.require_namespace(&request.namespace)?;
                }
                BatchWrite::RemoveKnowledge { doc_id } => {
                    let namespace = self
                        .hub
                        .knowledge
                        .get(doc_id)
                        .map(|doc| doc.namespace.clone());
                    if let Some(namespace) = namespace {
                        self.check(AccessRight::Write, &namespace, Some(doc_id))?;
                    }
                }
                BatchWrite::RemoveEpisode { episode_id } => {
                    let namespace = self
                        .hub
                        .episodes
                        .get(episode_id)
                        .map(|episode| episode.namespace.clone());
                    if let Some(namespace) = namespace {
                        self.check(AccessRight::Write, &namespace, Some(episode_id))?;
                    }
                }
                BatchWrite::UpsertConcept(request) => {
                    self.check(
                        AccessRight::Write,
                        &request.namespace,
                        Some(request.concept_id.trim()),
                    )?;
                    self.check_hidden_concept_id(&request.namespace, &request.concept_id)?;
                    self.hub.access.require_namespace(&request.namespace)?;
                    concept_scopes.insert(
                        request.concept_id.trim().to_string(),
                        Some(request.namespace.clone()),
                    );
                }
                BatchWrite::Relate(request) => {
                    let from = request.from.trim();
                    let namespace = match concept_scopes.get(from) {
                        Some(namespace) => namespace.clone(),
                        None => self
                            .hub
                            .graph
                            .get_concept(from)
                            .map(|concept| concept.namespace.clone()),
                    };
                    if let Some(namespace) = namespace {
                        self.check(AccessRight::Write, &namespace, Some(from))?;
                        let to = request.to.trim();
                        let to_namespace = match concept_scopes.get(to) {
                            Some(namespace) => namespace.clone(),
                            None => self
                                .hub
                                .graph
                                .get_concept(to)
                                .map(|concept| concept.namespace.clone()),
                        };
                        if let Some(to_namespace) =
                            to_namespace.filter(|to_namespace| to_namespace != &namespace)
                        {
                            self.check(AccessRight::Write, &to_namespace, Some(to))?;
                        }
                    }
                }
                BatchWrite::RemoveConcept { concept_id } => {
                    let id = concept_id.trim();
                    let namespace = match concept_scopes.get(id) {
                        Some(namespace) => namespace.clone(),
                        None => self
                            .hub
                            .graph
                            .get_concept(id)
                            .map(|concept| concept.namespace.clone()),
                    };
                    if let Some(namespace) = namespace {
                        self.check(AccessRight::Write, &namespace, Some(id))?;
                    }
                    concept_scopes.insert(id.to_string(), None);
                }
                BatchWrite::Unrelate { relation_id } => {
                    let namespace = self
                        .hub
                        .graph
                        .get_relation(relation_id)
                        .map(|relation| relation.namespace.clone());
                    if let Some(namespace) = namespace {
                        self.check(AccessRight::Write, &namespace, Some(relation_id))?;
                    }
                }
            }
        }
        self.hub.write_batch(writes)
    }

    /// 创建或更新一个概念；需要目标命名空间的 `write` 权利。
    pub fn upsert_concept(&mut self, request: ConceptRequest) -> Result<Concept> {
        self.ensure_mutation_usable()?;
        let namespace = request.namespace.clone();
        self.check(
            AccessRight::Write,
            &namespace,
            Some(request.concept_id.as_str()),
        )?;
        self.check_hidden_concept_id(&namespace, &request.concept_id)?;
        self.hub.access.require_namespace(&namespace)?;
        self.hub.ensure_workspace_admission()?;
        self.hub.graph.upsert_concept(request)
    }

    /// 按 ID 获取概念；目标不在令牌可读范围时返回 `PermissionDenied`。
    pub fn get_concept(&mut self, concept_id: &str) -> Result<Option<Concept>> {
        self.ensure_active()?;
        let Some(concept) = self.hub.graph.get_concept(concept_id).cloned() else {
            return Ok(None);
        };
        self.check(AccessRight::Read, &concept.namespace, Some(concept_id))?;
        Ok(Some(concept))
    }

    /// 列出令牌可读命名空间内的概念，按概念 ID 排序；会话失效或撤销时返回权限错误。
    pub fn try_list_concepts(&self) -> Result<Vec<Concept>> {
        self.ensure_active()?;
        Ok(self
            .hub
            .graph
            .list_concepts(None)
            .into_iter()
            .filter(|concept| self.capability.namespaces.contains(&concept.namespace))
            .collect())
    }

    /// 列出令牌可读命名空间内的概念；兼容旧签名，失效／撤销会话返回空表。可靠区分用 [`Self::try_list_concepts`]。
    pub fn list_concepts(&self) -> Vec<Concept> {
        self.try_list_concepts().unwrap_or_default()
    }

    /// 删除概念（并级联删除其关系）；需要概念所在命名空间的 `write` 权利。
    pub fn remove_concept(&mut self, concept_id: &str) -> Result<bool> {
        self.ensure_mutation_usable()?;
        let Some(concept) = self.hub.graph.get_concept(concept_id).cloned() else {
            return Ok(false);
        };
        self.check(AccessRight::Write, &concept.namespace, Some(concept_id))?;
        self.hub.graph.remove_concept(concept_id)
    }

    /// 新增 / 更新关系；两端必须在同一命名空间，且需要该命名空间的 `write` 权利。
    pub fn relate(&mut self, request: RelationRequest) -> Result<Relation> {
        self.ensure_mutation_usable()?;
        let from_id = request.from.trim().to_string();
        let Some(from) = self.hub.graph.get_concept(&from_id).cloned() else {
            return Err(MemoryError::NotFound(format!(
                "关系起点概念不存在: {from_id}"
            )));
        };
        self.check(AccessRight::Write, &from.namespace, Some(&from_id))?;
        let to_id = request.to.trim();
        let Some(to) = self.hub.graph.get_concept(to_id).cloned() else {
            return Err(MemoryError::NotFound(format!(
                "关系终点概念不存在: {to_id}"
            )));
        };
        if to.namespace != from.namespace {
            self.check(AccessRight::Write, &to.namespace, Some(to_id))?;
        }
        self.hub.ensure_workspace_admission()?;
        self.hub.graph.relate(request)
    }

    /// 按精确 relation_id 删除关系；需要关系所在命名空间的 `write` 权利。
    pub fn unrelate(&mut self, relation_id: &str) -> Result<bool> {
        self.ensure_mutation_usable()?;
        let Some(relation) = self.hub.graph.get_relation(relation_id).cloned() else {
            return Ok(false);
        };
        self.check(AccessRight::Write, &relation.namespace, Some(relation_id))?;
        self.hub.graph.unrelate(relation_id)
    }

    /// 按 ID 获取关系；目标不在令牌可读范围时返回 `PermissionDenied`。
    pub fn get_relation(&mut self, relation_id: &str) -> Result<Option<Relation>> {
        self.ensure_active()?;
        let Some(relation) = self.hub.graph.get_relation(relation_id).cloned() else {
            return Ok(None);
        };
        self.check(AccessRight::Read, &relation.namespace, Some(relation_id))?;
        Ok(Some(relation))
    }

    /// 列出令牌可读命名空间内的关系，按 relation_id 排序；会话失效或撤销时返回权限错误。
    pub fn try_list_relations(&self) -> Result<Vec<Relation>> {
        self.ensure_active()?;
        Ok(self
            .hub
            .graph
            .list_relations(None)
            .into_iter()
            .filter(|relation| self.capability.namespaces.contains(&relation.namespace))
            .collect())
    }

    /// 列出令牌可读命名空间内的关系；兼容旧签名，失效／撤销会话返回空表。可靠区分用 [`Self::try_list_relations`]。
    pub fn list_relations(&self) -> Vec<Relation> {
        self.try_list_relations().unwrap_or_default()
    }

    /// 从文本 / 显式种子出发做有界多跳联想。
    ///
    /// 只在令牌可读命名空间内匹配概念、沿关系遍历，并只返回可读命名空间里满足生命周期过滤的知识；
    /// 隐藏命名空间的概念不会成为种子，也不会通过路径 / 知识结果泄露。指定 `options.namespace`
    /// 时需要该命名空间的 `read` 权利（越权 `PermissionDenied`）。
    pub fn associate(
        &mut self,
        query: &str,
        options: &AssociationOptions,
    ) -> Result<AssociationResult> {
        self.ensure_active()?;
        if let Some(namespace) = &options.namespace {
            self.check(AccessRight::Read, namespace, None)?;
        }
        let readable = self.capability.namespaces.clone();
        self.hub.associate_scoped(query, options, Some(&readable))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_session_cannot_bypass_poisoned_hub() {
        let dir = tempfile::tempdir().unwrap();
        let mut hub = MemoryHub::open(dir.path()).unwrap();
        hub.create_namespace("alpha").unwrap();
        let grant = hub
            .grant_capability(
                GrantRequest::new("poison-session")
                    .rights([AccessRight::Read, AccessRight::Write])
                    .namespace("alpha"),
            )
            .unwrap();
        let mut session = hub.session(&grant.token).unwrap();
        let doc = session
            .remember(RememberRequest::new("before poison", "facts").namespace("alpha"))
            .unwrap()
            .doc
            .unwrap();

        // 模拟 write_batch 在回滚失败后把同一个 hub 置为 poisoned。
        session.hub.poison_for_test("injected rollback failure");
        assert!(matches!(
            session.remember(RememberRequest::new("after poison", "facts").namespace("alpha")),
            Err(MemoryError::Io(_))
        ));
        assert!(matches!(
            session.update_metadata(&doc.doc_id, KnowledgeUpdate::new().tags(["edited"])),
            Err(MemoryError::Io(_))
        ));
        assert!(matches!(
            session.remove(&doc.doc_id),
            Err(MemoryError::Io(_))
        ));
        assert!(matches!(
            session.write_batch(Vec::new()),
            Err(MemoryError::Io(_))
        ));
        // 缺失目标也必须是 poisoned 的 Io，不能先返回 NotFound 或成功的 removed:false。
        assert!(matches!(
            session.confirm("missing_doc"),
            Err(MemoryError::Io(_))
        ));
        assert!(matches!(
            session.update_metadata("missing_doc", KnowledgeUpdate::new().tags(["late"])),
            Err(MemoryError::Io(_))
        ));
        assert!(matches!(
            session.reinforce("missing_doc", 1),
            Err(MemoryError::Io(_))
        ));
        assert!(matches!(
            session.remove("missing_doc"),
            Err(MemoryError::Io(_))
        ));
        assert!(matches!(
            session.record_episode(EpisodeRequest::new(1, "late").episode_id("missing_event")),
            Err(MemoryError::Io(_))
        ));
        assert!(matches!(
            session.retract_episode("missing_event", "late", 2),
            Err(MemoryError::Io(_))
        ));
        assert!(matches!(
            session.correct_episode(
                "missing_event",
                EpisodeRequest::new(1, "replacement").episode_id("replacement_event"),
                "late",
                2
            ),
            Err(MemoryError::Io(_))
        ));
        assert!(matches!(
            session.remove_episode("missing_event"),
            Err(MemoryError::Io(_))
        ));
        assert!(matches!(
            session.upsert_concept(
                ConceptRequest::new("missing_concept", "Missing").namespace("alpha")
            ),
            Err(MemoryError::Io(_))
        ));
        assert!(matches!(
            session.remove_concept("missing_concept"),
            Err(MemoryError::Io(_))
        ));
        assert!(matches!(
            session.relate(RelationRequest::new("missing_a", "missing_b", "uses")),
            Err(MemoryError::Io(_))
        ));
        assert!(matches!(
            session.unrelate("missing_relation"),
            Err(MemoryError::Io(_))
        ));
        // 只读查询仍可用于诊断；写入全部拒绝且原文档不变。
        assert!(session
            .search("before poison", &SearchOptions::default())
            .is_ok());
        assert!(session.get(&doc.doc_id).unwrap().unwrap().tags.is_empty());
        drop(session);
        assert_eq!(
            hub.get_knowledge(&doc.doc_id).unwrap().text,
            "before poison"
        );
        assert!(hub.poisoned_reason().is_some());
        drop(hub);

        let reopened = MemoryHub::open(dir.path()).unwrap();
        assert!(reopened.poisoned_reason().is_none());
        assert!(reopened.get_knowledge(&doc.doc_id).is_some());
    }
}
