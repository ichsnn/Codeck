use codeck_core::protocol::RiskLevel;
use regex::Regex;
use std::sync::LazyLock;

/// Information extracted from a detected permission prompt
#[derive(Debug, Clone)]
pub struct PermissionInfo {
    pub action: String,
    pub detail: String,
    pub risk_level: RiskLevel,
}

static PERMISSION_PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    vec![
        // Generic y/n prompts
        Regex::new(r"(?i)(do you want to|allow|proceed|confirm|approve).*\(y/n\)").unwrap(),
        // Action-specific prompts
        Regex::new(r"(?i)(edit|write|create|delete|run|execute|install).*\?\s*(\(y/n\))?").unwrap(),
        // Claude Code specific patterns
        Regex::new(r"(?i)allow .+ to .+\?").unwrap(),
        Regex::new(r"(?i)do you want to (allow|run|execute|proceed)").unwrap(),
    ]
});

static ACTION_PATTERNS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    vec![
        (Regex::new(r"(?i)\b(edit|write|modify)\b").unwrap(), "Edit file"),
        (Regex::new(r"(?i)\b(create|new file)\b").unwrap(), "Create file"),
        (Regex::new(r"(?i)\b(delete|remove)\b").unwrap(), "Delete file"),
        (Regex::new(r"(?i)\b(run|execute|command)\b").unwrap(), "Run command"),
        (Regex::new(r"(?i)\b(install|npm|pip|cargo)\b").unwrap(), "Install package"),
        (Regex::new(r"(?i)\bread\b").unwrap(), "Read file"),
    ]
});

/// Detect if terminal output contains a permission prompt
pub fn detect_permission(output: &str) -> Option<PermissionInfo> {
    // Check each line against permission patterns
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

/// Extract the action type and detail from a permission prompt line
fn extract_action_detail(line: &str) -> (String, String) {
    for (pattern, action_name) in ACTION_PATTERNS.iter() {
        if pattern.is_match(line) {
            return (action_name.to_string(), line.to_string());
        }
    }
    ("Unknown action".to_string(), line.to_string())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_yn_prompt() {
        let output = "Do you want to proceed? (y/n)";
        let info = detect_permission(output);
        assert!(info.is_some());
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
}
