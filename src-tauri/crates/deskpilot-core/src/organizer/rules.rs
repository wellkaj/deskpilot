//! Rule data model, condition matching and template rendering.

use super::categories::{CATEGORIES, category_of};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Rule {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    /// Lower numbers are evaluated first.
    pub priority: i32,
    pub match_mode: MatchMode,
    pub conditions: Vec<Condition>,
    pub actions: Vec<Action>,
    /// Stop evaluating further rules once this rule matched.
    pub stop_on_match: bool,
}

impl Rule {
    pub fn new(id: impl Into<String>, name: impl Into<String>, priority: i32) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            enabled: true,
            priority,
            match_mode: MatchMode::All,
            conditions: Vec::new(),
            actions: Vec::new(),
            stop_on_match: true,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum MatchMode {
    #[default]
    All,
    Any,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Field {
    Name,
    Extension,
    Size,
    CreatedDaysAgo,
    ModifiedDaysAgo,
    AccessedDaysAgo,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Op {
    Eq,
    In,
    Contains,
    Glob,
    Regex,
    Gt,
    Lt,
    Between,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Condition {
    pub field: Field,
    pub op: Op,
    pub value: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    Move { target: String },
    Rename { template: String },
    Trash,
}

/// Metadata snapshot of one file used for matching and planning.
#[derive(Debug, Clone)]
pub struct FileFacts {
    pub path: PathBuf,
    /// Full file name, e.g. `report.pdf`.
    pub name: String,
    /// File name without extension (`report`).
    pub stem: String,
    /// Extension without dot, lowercased (`pdf`).
    pub ext: String,
    pub category: &'static str,
    pub size: u64,
    pub created: SystemTime,
    pub modified: SystemTime,
    pub accessed: SystemTime,
    /// Reference "now" used for `*_days_ago` fields.
    pub now: SystemTime,
}

impl FileFacts {
    pub fn from_path(path: &Path, now: SystemTime) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        if !meta.is_file() {
            return None;
        }
        let name = path.file_name()?.to_string_lossy().into_owned();
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| name.clone());
        let ext = path
            .extension()
            .map(|s| s.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let category = category_of(&ext);
        Some(Self {
            path: path.to_path_buf(),
            name,
            stem,
            ext,
            category,
            size: meta.len(),
            created: meta.created().unwrap_or(UNIX_EPOCH_FALLBACK),
            modified: meta.modified().unwrap_or(UNIX_EPOCH_FALLBACK),
            accessed: meta.accessed().unwrap_or(UNIX_EPOCH_FALLBACK),
            now,
        })
    }

    pub fn days_since(&self, t: SystemTime) -> f64 {
        self.now
            .duration_since(t)
            .map(|d| d.as_secs_f64() / 86_400.0)
            .unwrap_or(0.0)
    }
}

const UNIX_EPOCH_FALLBACK: SystemTime = SystemTime::UNIX_EPOCH;

impl Rule {
    /// Returns true when all/any conditions of this rule match the file.
    /// A rule without conditions never matches (safety default).
    pub fn matches(&self, f: &FileFacts) -> bool {
        if self.conditions.is_empty() {
            return false;
        }
        match self.match_mode {
            MatchMode::All => self.conditions.iter().all(|c| c.matches(f)),
            MatchMode::Any => self.conditions.iter().any(|c| c.matches(f)),
        }
    }
}

impl Condition {
    pub fn matches(&self, f: &FileFacts) -> bool {
        match self.field {
            Field::Name => self.match_text(&f.name),
            Field::Extension => {
                let list = match &self.value {
                    Value::Array(a) => a.clone(),
                    other => vec![other.clone()],
                };
                match self.op {
                    Op::In | Op::Eq => list.iter().any(|v| {
                        v.as_str()
                            .map(|s| s.trim_start_matches('.').to_ascii_lowercase() == f.ext)
                            .unwrap_or(false)
                    }),
                    _ => self.match_text(&f.ext),
                }
            }
            Field::Size => self.match_number(f.size as f64),
            Field::CreatedDaysAgo => self.match_number(f.days_since(f.created)),
            Field::ModifiedDaysAgo => self.match_number(f.days_since(f.modified)),
            Field::AccessedDaysAgo => self.match_number(f.days_since(f.accessed)),
        }
    }

    fn match_text(&self, actual: &str) -> bool {
        let actual_lc = actual.to_ascii_lowercase();
        let wanted = self.value.as_str().unwrap_or_default().to_ascii_lowercase();
        match self.op {
            Op::Eq => actual_lc == wanted,
            Op::Contains => actual_lc.contains(&wanted),
            Op::In => self
                .value
                .as_array()
                .map(|arr| {
                    arr.iter().any(|v| {
                        v.as_str()
                            .map(|s| s.to_ascii_lowercase() == actual_lc)
                            .unwrap_or(false)
                    })
                })
                .unwrap_or(false),
            Op::Glob => regex_match(&glob_to_regex(&wanted), actual),
            Op::Regex => regex_match(&wanted, actual),
            Op::Gt | Op::Lt | Op::Between => false,
        }
    }

    fn match_number(&self, actual: f64) -> bool {
        let want = match &self.value {
            Value::Number(n) => n.as_f64(),
            Value::String(s) => parse_number(s),
            _ => None,
        };
        let Some(want) = want else { return false };
        match self.op {
            Op::Eq => (actual - want).abs() < f64::EPSILON,
            Op::Gt => actual > want,
            Op::Lt => actual < want,
            Op::Between => {
                let Some(arr) = self.value.as_array() else {
                    return false;
                };
                if arr.len() != 2 {
                    return false;
                }
                let lo = num_from_json(&arr[0]);
                let hi = num_from_json(&arr[1]);
                match (lo, hi) {
                    (Some(lo), Some(hi)) => actual >= lo && actual <= hi,
                    _ => false,
                }
            }
            _ => false,
        }
    }
}

fn num_from_json(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => parse_number(s),
        _ => None,
    }
}

/// Parses `123`, `"123"`, `"100KB"`, `"10MB"`, `"1.5GB"`, `"2TB"`.
pub fn parse_number(s: &str) -> Option<f64> {
    let t = s.trim().to_ascii_uppercase();
    let suffixes: &[(&str, f64)] = &[
        ("TB", 1024.0 * 1024.0 * 1024.0 * 1024.0),
        ("GB", 1024.0 * 1024.0 * 1024.0),
        ("MB", 1024.0 * 1024.0),
        ("KB", 1024.0),
        ("B", 1.0),
    ];
    for (suf, mult) in suffixes {
        if let Some(num) = t.strip_suffix(suf) {
            return num.trim().parse::<f64>().ok().map(|n| n * mult);
        }
    }
    t.parse::<f64>().ok()
}

fn glob_to_regex(glob: &str) -> String {
    let mut re = String::from("^");
    for ch in glob.chars() {
        match ch {
            '*' => re.push_str(".*"),
            '?' => re.push('.'),
            c => {
                if "\\.+()|[]{}^$".contains(c) {
                    re.push('\\');
                }
                re.push(c);
            }
        }
    }
    re.push('$');
    re
}

fn regex_match(pattern: &str, text: &str) -> bool {
    regex::RegexBuilder::new(pattern)
        .case_insensitive(true)
        .build()
        .map(|re| re.is_match(text))
        .unwrap_or(false)
}

/// Characters that are not allowed in a Windows file or directory name.
fn sanitize_component(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' => '_',
            c if (c as u32) < 0x20 => '_',
            c => c,
        })
        .collect::<String>()
        .trim()
        .trim_end_matches(['.', ' '])
        .to_string()
}

/// Render a template string for a file.
///
/// Supported variables:
/// `{name}` (stem), `{filename}` (full name), `{ext}`, `{category}` (id),
/// `{label}` (Chinese category label), `{desktop}`, `{rule}`,
/// `{yyyy}`, `{MM}`, `{dd}`, `{HH}`, `{mm}` (from the file's modified time).
///
/// Substituted values are sanitised so they can be used as path components.
pub fn render_template(template: &str, f: &FileFacts, desktop: &Path, rule_name: &str) -> String {
    use chrono::{DateTime, Datelike, Local, Timelike};
    let dt: DateTime<Local> = f.modified.into();
    let mut out = String::with_capacity(template.len() + 16);
    let chars: Vec<char> = template.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '{'
            && let Some(rel_end) = chars[i + 1..].iter().position(|c| *c == '}')
        {
            let key: String = chars[i + 1..i + 1 + rel_end].iter().collect();
            let replacement: Option<String> = match key.as_str() {
                "name" => Some(sanitize_component(&f.stem)),
                "filename" => Some(sanitize_component(&f.name)),
                "ext" => Some(sanitize_component(&f.ext)),
                "category" => Some(f.category.to_string()),
                "label" => Some(super::categories::label_of(f.category).to_string()),
                "desktop" => Some(desktop.to_string_lossy().into_owned()),
                "rule" => Some(sanitize_component(rule_name)),
                "yyyy" => Some(format!("{:04}", dt.year())),
                "MM" => Some(format!("{:02}", dt.month())),
                "dd" => Some(format!("{:02}", dt.day())),
                "HH" => Some(format!("{:02}", dt.hour())),
                "mm" => Some(format!("{:02}", dt.minute())),
                _ => None,
            };
            if let Some(r) = replacement {
                out.push_str(&r);
                i += rel_end + 2;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Built-in rules: one folder per category, plus an opt-in monthly archive rule.
///
/// When the plan is executed these built-in rules are NOT included in the
/// journal: the result is folded into a single reversible "move file to
/// `<desktop>/<label>/<name>`" operation.
pub fn default_rules() -> Vec<Rule> {
    let mut rules = Vec::new();
    let mut priority = 10;
    for c in CATEGORIES {
        if c.id == "other" || c.exts.is_empty() {
            continue;
        }
        let mut rule = Rule::new(
            format!("builtin:{}", c.id),
            format!("{}归类", c.label),
            priority,
        );
        rule.conditions.push(Condition {
            field: Field::Extension,
            op: Op::In,
            value: json!(c.exts),
        });
        rule.actions.push(Action::Move {
            target: format!("{{desktop}}/{}", c.label),
        });
        rules.push(rule);
        priority += 10;
    }

    let mut monthly = Rule::new("builtin:monthly", "按月份归档（30 天以上）", 500);
    monthly.enabled = false;
    monthly.conditions.push(Condition {
        field: Field::ModifiedDaysAgo,
        op: Op::Gt,
        value: json!(30),
    });
    monthly.actions.push(Action::Move {
        target: "{desktop}/归档/{yyyy}-{MM}".into(),
    });
    rules.push(monthly);

    rules
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn facts(name: &str, size: u64, modified_days_ago: u64) -> FileFacts {
        let now = SystemTime::now();
        let modified = now - Duration::from_secs(modified_days_ago * 86_400);
        let p = PathBuf::from(name);
        let stem = p
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let ext = p
            .extension()
            .map(|s| s.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        FileFacts {
            path: p,
            name: name.to_string(),
            stem,
            category: category_of(&ext),
            ext,
            size,
            created: modified,
            modified,
            accessed: modified,
            now,
        }
    }

    #[test]
    fn extension_and_age_rule_matches() {
        let mut rule = Rule::new("r1", "安装包归档", 10);
        rule.conditions = vec![
            Condition {
                field: Field::Extension,
                op: Op::In,
                value: json!(["exe", "msi"]),
            },
            Condition {
                field: Field::ModifiedDaysAgo,
                op: Op::Gt,
                value: json!(30),
            },
        ];
        assert!(rule.matches(&facts("setup.exe", 10, 45)));
        assert!(!rule.matches(&facts("setup.exe", 10, 5)));
        assert!(!rule.matches(&facts("photo.png", 10, 45)));

        rule.match_mode = MatchMode::Any;
        assert!(rule.matches(&facts("photo.png", 10, 45)));
    }

    #[test]
    fn empty_conditions_never_match() {
        let rule = Rule::new("empty", "空规则", 10);
        assert!(!rule.matches(&facts("a.txt", 1, 0)));
    }

    #[test]
    fn size_conditions_accept_suffixes() {
        let c = Condition {
            field: Field::Size,
            op: Op::Gt,
            value: json!("10MB"),
        };
        assert!(c.matches(&facts("big.bin", 11 * 1024 * 1024, 0)));
        assert!(!c.matches(&facts("small.bin", 1024, 0)));
        assert!((parse_number("1.5GB").unwrap() - 1.5 * 1024.0 * 1024.0 * 1024.0).abs() < 1.0);
    }

    #[test]
    fn name_glob_and_regex() {
        let glob = Condition {
            field: Field::Name,
            op: Op::Glob,
            value: json!("IMG_*"),
        };
        assert!(glob.matches(&facts("IMG_2024.png", 1, 0)));
        assert!(!glob.matches(&facts("photo.png", 1, 0)));

        let re = Condition {
            field: Field::Name,
            op: Op::Regex,
            value: json!(r"^screenshot\d+\.png$"),
        };
        assert!(re.matches(&facts("screenshot42.png", 1, 0)));
        assert!(!re.matches(&facts("screenshot.png", 1, 0)));
    }

    #[test]
    fn template_renders_date_and_category() {
        let mut f = facts("report.pdf", 1024, 0);
        // 2024-03-05 09:07 local time
        let dt = chrono::Local
            .with_ymd_and_hms(2024, 3, 5, 9, 7, 0)
            .single()
            .unwrap();
        f.modified = dt.into();
        let out = render_template(
            "{desktop}/文档/{yyyy}-{MM}/{name}_{category}.{ext}",
            &f,
            Path::new("C:/Users/me/Desktop"),
            "r",
        );
        assert_eq!(out, "C:/Users/me/Desktop/文档/2024-03/report_documents.pdf");
    }

    #[test]
    fn template_sanitizes_illegal_chars() {
        let f = facts("a:b?.txt", 1, 0);
        let out = render_template("{name}", &f, Path::new("C:/d"), "r");
        assert!(!out.contains(':'));
        assert!(!out.contains('?'));
    }

    use chrono::TimeZone;

    #[test]
    fn default_rules_cover_categories() {
        let rules = default_rules();
        assert!(rules.len() >= 11);
        assert!(rules.iter().any(|r| r.id == "builtin:images" && r.enabled));
        let monthly = rules.iter().find(|r| r.id == "builtin:monthly").unwrap();
        assert!(!monthly.enabled);
    }
}
