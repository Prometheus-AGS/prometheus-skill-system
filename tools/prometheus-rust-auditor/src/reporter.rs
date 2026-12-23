use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::str::FromStr;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Critical,
    High,
    Medium,
    Low,
    Info,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Finding {
    pub severity: Severity,
    pub phase: String,
    pub crate_name: String,
    pub message: String,
    pub file: Option<String>,
    pub line: Option<u32>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Report {
    pub phase: String,
    pub findings: Vec<Finding>,
}

impl Finding {
    pub fn workspace(phase: &str, severity: Severity, message: impl Into<String>) -> Self {
        Self {
            severity,
            phase: phase.into(),
            crate_name: "workspace".into(),
            message: message.into(),
            file: None,
            line: None,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Coverage {
    requested: Vec<String>,
    completed: Vec<String>,
    unavailable: std::collections::BTreeMap<String, String>,
}

impl Coverage {
    pub fn new<'a>(checks: impl Iterator<Item = &'a str>) -> Self {
        let requested: Vec<_> = checks.map(str::to_owned).collect();
        let unavailable = requested.iter().map(|c| (c.clone(), "missing result".into())).collect();
        Self { requested, completed: Vec::new(), unavailable }
    }

    pub fn record(&mut self, name: &str, result: Result<()>) {
        match result {
            Ok(()) => {
                self.unavailable.remove(name);
                self.completed.push(name.into());
            }
            Err(err) => {
                self.unavailable.insert(name.into(), format!("{err:#}"));
            }
        }
    }
}

impl Report {
    pub fn exit_code(&self) -> i32 {
        i32::from(self.findings.iter().any(|f| !matches!(f.severity, Severity::Info)))
    }

    pub fn to_json(&self) -> Result<String> {
        serde_json::to_string_pretty(self).map_err(Into::into)
    }

    pub fn print(&self, fmt: &OutputFormat) {
        let mut coverage = Coverage::new(std::iter::once(self.phase.as_str()));
        coverage.record(&self.phase, Ok(()));
        if let Err(err) = self.emit(fmt, &coverage) {
            eprintln!("reporting failed: {err}");
        }
    }

    /// Retain the phase and findings fields and add coverage alongside them.
    pub fn emit(&self, fmt: &OutputFormat, coverage: &Coverage) -> Result<i32> {
        use serde_json::json;
        use std::io::Write as _;
        let incomplete = coverage.requested.is_empty()
            || !coverage.unavailable.is_empty()
            || coverage.requested != coverage.completed;
        let exit = if incomplete { 2 } else { self.exit_code() };
        let mut out = std::io::stdout().lock();
        match fmt {
            OutputFormat::Json => {
                let mut value = serde_json::to_value(self)?;
                value["coverage"] = serde_json::to_value(coverage)?;
                value["exit_code"] = json!(exit);
                writeln!(out, "{value:#}")?;
            }
            OutputFormat::Text => {
                let symbol = if exit == 0 { "✓" } else { "✗" };
                writeln!(out, "{symbol} Phase [{}] (exit {exit})", self.phase)?;
                writeln!(out, "Requested: {}", coverage.requested.join(", "))?;
                writeln!(out, "Completed: {}", coverage.completed.join(", "))?;
                for (check, reason) in &coverage.unavailable {
                    writeln!(out, "Unavailable: {check} ({reason})")?;
                }
                for f in &self.findings {
                    let file = f.file.as_deref().unwrap_or(&f.crate_name);
                    let line = f.line.map_or_else(String::new, |n| format!(":{n}"));
                    writeln!(out, "[{:?}] {} {file}{line} {}", f.severity, f.phase, f.message)?;
                }
            }
            OutputFormat::Sarif => {
                let results: Vec<_> = self.findings.iter().map(|f| {
                    let level = match f.severity {
                        Severity::Critical | Severity::High => "error",
                        Severity::Medium | Severity::Low => "warning",
                        Severity::Info => "note",
                    };
                    json!({"level":level,"message":{"text":f.message},"properties":{"finding":f}})
                }).collect();
                let document = json!({"version":"2.1.0","runs":[{
                    "tool":{"driver":{"name":"prometheus-rust-auditor"}},
                    "invocations":[{"executionSuccessful":!incomplete,"exitCode":exit}],
                    "properties":{"phase":self.phase,"coverage":coverage},
                    "results":results
                }]});
                writeln!(out, "{document}")?;
            }
        }
        out.flush()?;
        Ok(exit)
    }
}

#[derive(Debug, Clone)]
pub enum OutputFormat {
    Text,
    Json,
    Sarif,
}

impl FromStr for OutputFormat {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "text" => Ok(Self::Text),
            "json" => Ok(Self::Json),
            "sarif" => Ok(Self::Sarif),
            other => anyhow::bail!("unknown output format: {other}; use text|json|sarif"),
        }
    }
}
