use codeck_core::config::AutoApproveRule;
use codeck_core::protocol::RiskLevel;
use glob_match::glob_match;
use regex::Regex;
use std::sync::LazyLock;

/// Information extracted from a detected permission prompt
#[derive(Debug, Clone)]
pub struct PermissionInfo {
    pub action: String,
    pub detail: String,
    pub risk_level: RiskLevel,
}

// ── Permission detection patterns ──────────────────────────────────

static PERMISSION_PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    vec![
        // Claude Code tool approval: "Allow Read tool?" / "Allow Bash tool?"
        Regex::new(r"(?i)allow\s+(Read|Write|Edit|Bash|Glob|Grep|WebFetch|WebSearch|Task|NotebookEdit)\s+tool\?").unwrap(),
        // Claude Code bash command: "Allow Bash: npm install?"
        Regex::new(r"(?i)allow\s+Bash:\s+.+\?").unwrap(),
        // Claude Code file operation: "Allow Edit: src/main.rs?" / "Allow Write: foo.txt?"
        Regex::new(r"(?i)allow\s+(Edit|Write|Read|Glob|Grep):\s+.+\?").unwrap(),
        // Generic y/n prompts
        Regex::new(r"(?i)(do you want to|allow|proceed|confirm|approve).*\(y/n\)").unwrap(),
        // Action-specific prompts
        Regex::new(r"(?i)(edit|write|create|delete|run|execute|install).*\?\s*(\(y/n\))?").unwrap(),
        // Claude Code generic "allow X to Y?"
        Regex::new(r"(?i)allow .+ to .+\?").unwrap(),
        // Claude Code "do you want to allow/run/execute/proceed"
        Regex::new(r"(?i)do you want to (allow|run|execute|proceed)").unwrap(),
    ]
});

// ── Detail extraction regexes ──────────────────────────────────────

/// Extracts command from "Allow Bash: <command>?"
static BASH_DETAIL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)allow\s+Bash:\s+(.+?)\s*\??$").unwrap());

/// Extracts path from "Allow Edit: <path>?" / "Allow Write: <path>?" etc.
static FILE_OP_DETAIL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)allow\s+(Edit|Write|Read|Glob|Grep):\s+(.+?)\s*\??$").unwrap());

/// Extracts tool name from "Allow <Tool> tool?"
static TOOL_DETAIL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)allow\s+(\w+)\s+tool\?").unwrap());

static ACTION_PATTERNS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    vec![
        (Regex::new(r"(?i)\b(edit|write|modify)\b").unwrap(), "Edit file"),
        (Regex::new(r"(?i)\b(create|new file)\b").unwrap(), "Create file"),
        (Regex::new(r"(?i)\b(delete|remove)\b").unwrap(), "Delete file"),
        (Regex::new(r"(?i)\b(run|execute|command|bash)\b").unwrap(), "Run command"),
        (Regex::new(r"(?i)\b(install|npm|pip|cargo)\b").unwrap(), "Install package"),
        (Regex::new(r"(?i)\bread\b").unwrap(), "Read file"),
    ]
});

// ── Public API ─────────────────────────────────────────────────────

/// Detect if terminal output contains a permission prompt
pub fn detect_permission(output: &str) -> Option<PermissionInfo> {
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        for pattern in PERMISSION_PATTERNS.iter() {
            if pattern.is_match(trimmed) {
                let (action, detail) = extract_action_detail(trimmed);
                let risk_level = classify_risk(&action, &detail);
                return Some(PermissionInfo {
                    action,
                    detail,
                    risk_level,
                });
            }
        }
    }

    None
}

/// Classify the risk level of an action
pub fn classify_risk(action: &str, detail: &str) -> RiskLevel {
    let action_lower = action.to_lowercase();
    let detail_lower = detail.to_lowercase();

    // Critical: system commands, sudo, destructive operations
    if detail_lower.contains("sudo")
        || detail_lower.contains("rm -rf")
        || detail_lower.contains("format")
        || detail_lower.contains("system")
    {
        return RiskLevel::Critical;
    }

    // High: run commands, install packages, delete files
    if action_lower.contains("run")
        || action_lower.contains("execute")
        || action_lower.contains("install")
        || action_lower.contains("delete")
    {
        return RiskLevel::High;
    }

    // Medium: edit/create files
    if action_lower.contains("edit")
        || action_lower.contains("create")
        || action_lower.contains("write")
        || action_lower.contains("modify")
    {
        return RiskLevel::Medium;
    }

    // Low: read operations
    RiskLevel::Low
}

/// Check if a permission should be auto-approved/denied based on config rules.
///
/// Returns `Some(true)` for auto-allow, `Some(false)` for auto-deny,
/// `None` if no rule matches (caller should prompt the user).
pub fn should_auto_approve(
    perm: &PermissionInfo,
    rules: &[AutoApproveRule],
) -> Option<bool> {
    for rule in rules {
        if !glob_match(&rule.pattern, &perm.detail) {
            continue;
        }

        // Check risk level ceiling
        if perm.risk_level.severity() > rule.risk_level_max.severity() {
            continue;
        }

        return match rule.action {
            codeck_core::config::ApproveAction::Allow => Some(true),
            codeck_core::config::ApproveAction::Deny => Some(false),
        };
    }

    None
}

// ── Internal helpers ───────────────────────────────────────────────

/// Extract the action type and detail from a permission prompt line.
///
/// Tries Claude Code-specific patterns first, then falls back to generic
/// keyword matching.
fn extract_action_detail(line: &str) -> (String, String) {
    // Claude Code: "Allow Bash: npm install?"
    if let Some(caps) = BASH_DETAIL_RE.captures(line) {
        let command = caps[1].trim().to_string();
        return ("Run command".to_string(), command);
    }

    // Claude Code: "Allow Edit: src/main.rs?"
    if let Some(caps) = FILE_OP_DETAIL_RE.captures(line) {
        let tool = &caps[1];
        let path = caps[2].trim().to_string();
        let action = match tool.to_lowercase().as_str() {
            "edit" | "write" => "Edit file",
            "read" | "glob" | "grep" => "Read file",
            _ => "Unknown action",
        };
        return (action.to_string(), path);
    }

    // Claude Code: "Allow Read tool?"
    if let Some(caps) = TOOL_DETAIL_RE.captures(line) {
        let tool = &caps[1];
        let action = match tool.to_lowercase().as_str() {
            "bash" => "Run command",
            "edit" | "write" | "notebookedit" => "Edit file",
            "read" | "glob" | "grep" => "Read file",
            "webfetch" | "websearch" | "task" => "Run command",
            _ => "Unknown action",
        };
        return (action.to_string(), tool.to_string());
    }

    // Fallback: generic keyword matching
    for (pattern, action_name) in ACTION_PATTERNS.iter() {
        if pattern.is_match(line) {
            return (action_name.to_string(), line.to_string());
        }
    }
    ("Unknown action".to_string(), line.to_string())
}

// ── Tests ──────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use codeck_core::config::{ApproveAction, RiskLevelConfig};

    // ── Detection: generic ────────────────────────────────────────

    #[test]
    fn detects_yn_prompt() {
        let output = "Do you want to proceed? (y/n)";
        assert!(detect_permission(output).is_some());
    }

    #[test]
    fn detects_edit_prompt() {
        let output = "Allow edit to src/main.rs? (y/n)";
        let info = detect_permission(output).unwrap();
        assert_eq!(info.action, "Edit file");
    }

    #[test]
    fn detects_run_command() {
        let output = "Run command: npm install? (y/n)";
        let info = detect_permission(output).unwrap();
        assert_eq!(info.action, "Run command");
    }

    #[test]
    fn ignores_normal_output() {
        let output = "Hello world\nCompiling project...";
        assert!(detect_permission(output).is_none());
    }

    // ── Detection: Claude Code tool patterns ──────────────────────

    #[test]
    fn detects_claude_bash_command() {
        let info = detect_permission("Allow Bash: npm install?").unwrap();
        assert_eq!(info.action, "Run command");
        assert_eq!(info.detail, "npm install");
    }

    #[test]
    fn detects_claude_edit_file() {
        let info = detect_permission("Allow Edit: src/main.rs?").unwrap();
        assert_eq!(info.action, "Edit file");
        assert_eq!(info.detail, "src/main.rs");
    }

    #[test]
    fn detects_claude_read_file() {
        let info = detect_permission("Allow Read: README.md?").unwrap();
        assert_eq!(info.action, "Read file");
        assert_eq!(info.detail, "README.md");
    }

    #[test]
    fn detects_claude_write_file() {
        let info = detect_permission("Allow Write: config.json?").unwrap();
        assert_eq!(info.action, "Edit file");
        assert_eq!(info.detail, "config.json");
    }

    #[test]
    fn detects_claude_tool_approval() {
        let info = detect_permission("Allow Bash tool?").unwrap();
        assert_eq!(info.action, "Run command");
        assert_eq!(info.detail, "Bash");
    }

    #[test]
    fn detects_claude_read_tool() {
        let info = detect_permission("Allow Read tool?").unwrap();
        assert_eq!(info.action, "Read file");
        assert_eq!(info.detail, "Read");
    }

    #[test]
    fn detects_in_multiline_output() {
        let output = "Thinking about the task...\nAnalyzing code...\nAllow Bash: cargo test?\nDone.";
        let info = detect_permission(output).unwrap();
        assert_eq!(info.action, "Run command");
        assert_eq!(info.detail, "cargo test");
    }

    // ── Risk classification ───────────────────────────────────────

    #[test]
    fn risk_critical_sudo() {
        assert_eq!(
            classify_risk("Run command", "sudo rm -rf /tmp/foo").severity(),
            RiskLevel::Critical.severity()
        );
    }

    #[test]
    fn risk_high_bash() {
        assert_eq!(
            classify_risk("Run command", "npm install").severity(),
            RiskLevel::High.severity()
        );
    }

    #[test]
    fn risk_medium_edit() {
        assert_eq!(
            classify_risk("Edit file", "src/main.rs").severity(),
            RiskLevel::Medium.severity()
        );
    }

    #[test]
    fn risk_low_read() {
        assert_eq!(
            classify_risk("Read file", "README.md").severity(),
            RiskLevel::Low.severity()
        );
    }

    // ── Auto-approve ──────────────────────────────────────────────

    fn make_perm(action: &str, detail: &str, risk: RiskLevel) -> PermissionInfo {
        PermissionInfo {
            action: action.to_string(),
            detail: detail.to_string(),
            risk_level: risk,
        }
    }

    #[test]
    fn auto_approve_allow_match() {
        let rules = vec![AutoApproveRule {
            pattern: "**/*.rs".to_string(),
            action: ApproveAction::Allow,
            risk_level_max: RiskLevelConfig::Medium,
        }];
        let perm = make_perm("Edit file", "src/main.rs", RiskLevel::Medium);
        assert_eq!(should_auto_approve(&perm, &rules), Some(true));
    }

    #[test]
    fn auto_approve_deny_match() {
        let rules = vec![AutoApproveRule {
            pattern: "*.env".to_string(),
            action: ApproveAction::Deny,
            risk_level_max: RiskLevelConfig::Critical,
        }];
        let perm = make_perm("Edit file", ".env", RiskLevel::Medium);
        assert_eq!(should_auto_approve(&perm, &rules), Some(false));
    }

    #[test]
    fn auto_approve_over_risk_skipped() {
        let rules = vec![AutoApproveRule {
            pattern: "*".to_string(),
            action: ApproveAction::Allow,
            risk_level_max: RiskLevelConfig::Low,
        }];
        // Risk is High, rule only allows up to Low → no match
        let perm = make_perm("Run command", "rm -rf /tmp", RiskLevel::High);
        assert_eq!(should_auto_approve(&perm, &rules), None);
    }

    #[test]
    fn auto_approve_no_match() {
        let rules = vec![AutoApproveRule {
            pattern: "**/*.rs".to_string(),
            action: ApproveAction::Allow,
            risk_level_max: RiskLevelConfig::Medium,
        }];
        let perm = make_perm("Edit file", "package.json", RiskLevel::Medium);
        assert_eq!(should_auto_approve(&perm, &rules), None);
    }

    #[test]
    fn auto_approve_first_rule_wins() {
        let rules = vec![
            AutoApproveRule {
                pattern: "**/*.rs".to_string(),
                action: ApproveAction::Deny,
                risk_level_max: RiskLevelConfig::Critical,
            },
            AutoApproveRule {
                pattern: "**/*".to_string(),
                action: ApproveAction::Allow,
                risk_level_max: RiskLevelConfig::Critical,
            },
        ];
        let perm = make_perm("Edit file", "src/main.rs", RiskLevel::Medium);
        // First rule matches → Deny
        assert_eq!(should_auto_approve(&perm, &rules), Some(false));
    }

    #[test]
    fn auto_approve_empty_rules() {
        let perm = make_perm("Edit file", "src/main.rs", RiskLevel::Medium);
        assert_eq!(should_auto_approve(&perm, &[]), None);
    }
}
