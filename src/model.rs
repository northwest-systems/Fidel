use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::env;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug)]
pub struct CliError(pub String);

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for CliError {}

impl From<std::io::Error> for CliError {
    fn from(err: std::io::Error) -> Self {
        CliError(err.to_string())
    }
}

impl From<serde_json::Error> for CliError {
    fn from(err: serde_json::Error) -> Self {
        CliError(err.to_string())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExpectedFile {
    pub items: Vec<ExpectedItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExpectedItem {
    pub id: String,
    pub description: String,
    pub basis: String,
    pub verification: String,
}

impl ExpectedFile {
    pub fn validate(&self) -> Result<(), CliError> {
        let mut seen = HashSet::new();
        for item in &self.items {
            if item.id.trim().is_empty() {
                return Err(CliError(
                    "expected.json contains an item with empty id".to_string(),
                ));
            }
            if !seen.insert(item.id.clone()) {
                return Err(CliError(format!(
                    "expected.json contains duplicate item id: {}",
                    item.id
                )));
            }
            if item.description.trim().is_empty() {
                return Err(CliError(format!(
                    "expected item '{}' has empty description",
                    item.id
                )));
            }
            if item.basis.trim().is_empty() {
                return Err(CliError(format!(
                    "expected item '{}' has empty basis",
                    item.id
                )));
            }
            if item.verification.trim().is_empty() {
                return Err(CliError(format!(
                    "expected item '{}' has empty verification",
                    item.id
                )));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpecDocument {
    pub path: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaselineArtifact {
    pub path: String,
    pub existed: bool,
    pub content: Option<String>,
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaselineState {
    pub workdir: String,
    pub git_root: Option<String>,
    pub base_commit: Option<String>,
    pub baseline_artifacts: Vec<BaselineArtifact>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AmendmentRecord {
    pub id: String,
    pub instruction_path: String,
    pub instruction: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added_expected: Vec<ExpectedItem>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub superseded_expected_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added_scope_paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added_specs: Vec<SpecDocument>,
    pub created_at_epoch: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkRecord {
    pub work_id: String,
    pub external_ref: Option<String>,
    pub instruction_path: String,
    pub instruction: String,
    pub specs: Vec<SpecDocument>,
    pub expected: ExpectedFile,
    pub implementer_session: Option<String>,
    pub baseline: BaselineState,
    pub target_artifacts: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scope_paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub amendments: Vec<AmendmentRecord>,
}

impl WorkRecord {
    pub fn all_expected_items(&self) -> Vec<&ExpectedItem> {
        let mut items: Vec<&ExpectedItem> = self.expected.items.iter().collect();
        for amend in &self.amendments {
            items.extend(amend.added_expected.iter());
        }
        items
    }

    pub fn superseded_map(&self) -> std::collections::BTreeMap<&str, &str> {
        let mut map = std::collections::BTreeMap::new();
        for amend in &self.amendments {
            for id in &amend.superseded_expected_ids {
                map.insert(id.as_str(), amend.id.as_str());
            }
        }
        map
    }

    pub fn active_expected_items(&self) -> Vec<&ExpectedItem> {
        let superseded = self.superseded_map();
        self.all_expected_items()
            .into_iter()
            .filter(|item| !superseded.contains_key(item.id.as_str()))
            .collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffEntry {
    pub id: String,
    pub source: String,
    pub path: String,
    pub status: String,
    pub diff: String,
    pub content_sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtifactEntry {
    pub diff_id: String,
    pub path: String,
    pub content: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnverifiedEntry {
    pub source: String,
    pub path: String,
    pub reason: String,
    pub content_sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotRecord {
    pub work_id: String,
    pub snapshot_hash: String,
    pub target_files: Vec<String>,
    pub diffs: Vec<DiffEntry>,
    pub artifacts: Vec<ArtifactEntry>,
    pub unverified: Vec<UnverifiedEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ExpectedVerdict {
    Satisfied,
    Missing,
    Unauthorized,
    Uncertain,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ActualVerdict {
    Authorized,
    Unauthorized,
    Uncertain,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewExpectedItem {
    pub id: String,
    pub verdict: ExpectedVerdict,
    #[serde(default)]
    pub actual_ids: Vec<String>,
    #[serde(default)]
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewActualItem {
    pub id: String,
    pub description: String,
    #[serde(default)]
    pub evidence: Vec<String>,
    #[serde(default)]
    pub expected_ids: Vec<String>,
    pub basis: Option<String>,
    pub verdict: ActualVerdict,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProposalItem {
    pub description: String,
    #[serde(default)]
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FindingEntry {
    Structured(StructuredFinding),
    Text(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StructuredFinding {
    pub issue: String,
    #[serde(default)]
    pub basis: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub action: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewFile {
    pub snapshot: String,
    pub reviewer_session: Option<String>,
    pub expected: Vec<ReviewExpectedItem>,
    pub actual: Vec<ReviewActualItem>,
    #[serde(default)]
    pub proposals: Vec<ProposalItem>,
    #[serde(default)]
    pub findings: Vec<FindingEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComparisonRow {
    pub expected: String,
    pub actual: String,
    pub proposal: String,
    pub verdict: String,
    pub expected_ref: Option<String>,
    pub actual_ref: Option<String>,
    pub evidence_refs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportFinding {
    pub issue: String,
    pub basis: String,
    pub target: String,
    pub action: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportSummary {
    pub expected: usize,
    pub actual: usize,
    pub satisfied: usize,
    pub missing: usize,
    pub unauthorized: usize,
    pub unverified: usize,
    pub proposals: usize,
    pub result: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DeltaItem {
    pub id: String,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub action: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ReportDelta {
    #[serde(default)]
    pub attempt: u32,
    #[serde(default)]
    pub repeated_delta: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub escalation_notice: Option<String>,
    #[serde(default)]
    pub missing: Vec<DeltaItem>,
    #[serde(default)]
    pub excess: Vec<DeltaItem>,
    #[serde(default)]
    pub unresolved: Vec<DeltaItem>,
    #[serde(default)]
    pub keep_satisfied: Vec<String>,
}

impl ReportDelta {
    pub fn has_gaps(&self) -> bool {
        !self.missing.is_empty() || !self.excess.is_empty() || !self.unresolved.is_empty()
    }

    pub fn delta_keys(&self) -> Vec<String> {
        let mut keys = Vec::new();
        for item in &self.missing {
            keys.push(format!("M:{}", item.id));
        }
        for item in &self.excess {
            keys.push(format!("X:{}:{}", item.id, item.files.join(",")));
        }
        for item in &self.unresolved {
            keys.push(format!("U:{}:{}", item.id, item.summary));
        }
        keys.sort();
        keys.dedup();
        keys
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportData {
    pub work_id: String,
    pub external_ref: Option<String>,
    pub instruction: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub amendments: Vec<AmendmentRecord>,
    pub specs: Vec<String>,
    pub comparison: Vec<ComparisonRow>,
    pub findings: Vec<ReportFinding>,
    #[serde(default)]
    pub delta: ReportDelta,
    pub summary: ReportSummary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkBundle {
    pub work: WorkRecord,
    #[serde(default)]
    pub snapshot: Option<SnapshotRecord>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub previous_snapshot_hashes: std::collections::BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub test_notes: Vec<String>,
    #[serde(default)]
    pub review: Option<ReviewFile>,
    #[serde(default)]
    pub report: Option<ReportData>,
    #[serde(default)]
    pub report_markdown: Option<String>,
    #[serde(default)]
    pub review_attempts: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_checked_snapshot: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub last_delta_keys: Vec<String>,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

pub fn data_root_dir() -> Result<PathBuf, CliError> {
    #[cfg(target_os = "windows")]
    {
        if let Ok(local) = env::var("LOCALAPPDATA") {
            if !local.trim().is_empty() {
                return Ok(PathBuf::from(local).join("fidel"));
            }
        }
        if let Ok(roaming) = env::var("APPDATA") {
            if !roaming.trim().is_empty() {
                return Ok(PathBuf::from(roaming).join("fidel"));
            }
        }
        if let Ok(home) = env::var("USERPROFILE") {
            if !home.trim().is_empty() {
                return Ok(PathBuf::from(home)
                    .join("AppData")
                    .join("Local")
                    .join("fidel"));
            }
        }
        Err(CliError(
            "Unable to determine local data directory (LOCALAPPDATA/APPDATA/USERPROFILE not set)"
                .to_string(),
        ))
    }

    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = env::var("HOME") {
            if !home.trim().is_empty() {
                return Ok(PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join("fidel"));
            }
        }
        Err(CliError(
            "Unable to determine local data directory (HOME not set)".to_string(),
        ))
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Ok(xdg) = env::var("XDG_DATA_HOME") {
            if !xdg.trim().is_empty() {
                return Ok(PathBuf::from(xdg).join("fidel"));
            }
        }
        if let Ok(home) = env::var("HOME") {
            if !home.trim().is_empty() {
                return Ok(PathBuf::from(home)
                    .join(".local")
                    .join("share")
                    .join("fidel"));
            }
        }
        Err(CliError(
            "Unable to determine local data directory (XDG_DATA_HOME/HOME not set)".to_string(),
        ))
    }
}

pub fn validate_work_id(work_id: &str) -> Result<(), CliError> {
    if work_id.is_empty()
        || work_id.contains('/')
        || work_id.contains('\\')
        || work_id.contains("..")
        || !work_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(CliError(format!("Invalid work ID: {work_id}")));
    }
    Ok(())
}

pub fn work_file(work_id: &str) -> Result<PathBuf, CliError> {
    validate_work_id(work_id)?;
    Ok(data_root_dir()?.join(format!("{work_id}.json")))
}

pub fn generate_work_id(seed: &[u8]) -> Result<String, CliError> {
    let root = data_root_dir()?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| CliError(format!("System clock error: {e}")))?;
    let pid = std::process::id();
    for attempt in 0u32..1000 {
        let mut material = Vec::new();
        material.extend_from_slice(&now.as_nanos().to_le_bytes());
        material.extend_from_slice(&pid.to_le_bytes());
        material.extend_from_slice(&attempt.to_le_bytes());
        material.extend_from_slice(seed);
        let hash = sha256_hex(&material);
        let candidate = format!("work-{}-{}", now.as_secs(), &hash[..8]);
        if !root.join(format!("{candidate}.json")).exists() {
            return Ok(candidate);
        }
    }
    Err(CliError("Failed to generate unique work ID".to_string()))
}

pub fn write_json_file<T: Serialize>(path: &Path, value: &T) -> Result<(), CliError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            CliError(format!(
                "Failed to create storage directory '{}': {e}",
                parent.display()
            ))
        })?;
    }
    let content = serde_json::to_string_pretty(value)?;
    fs::write(path, format!("{content}\n"))
        .map_err(|e| CliError(format!("Failed to write file '{}': {e}", path.display())))?;
    Ok(())
}

pub fn read_json_file<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T, CliError> {
    let raw = fs::read_to_string(path)
        .map_err(|e| CliError(format!("Failed to read file '{}': {e}", path.display())))?;
    serde_json::from_str(&raw)
        .map_err(|e| CliError(format!("Failed to parse JSON '{}': {e}", path.display())))
}
