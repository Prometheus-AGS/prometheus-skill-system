//! Read-only corpus adapter for an isolated Freefall service workspace.
//! Only pass prefiltered input from the frozen "inputs" packet on stdin.
//! Fixture projection follows Freefall's gate and line parity conventions.
use freefall_gate::{Action, Command, Platform, Rules, Verdict};
use freefall_lines::commands::{Elements, LineParser, Parsed, parse_line};
use serde_json::{Value, json};
use std::io::{self, Read};

type Result<T> = std::result::Result<T, &'static str>;

fn list(v: &Value) -> Result<&[Value]> {
    v.as_array().map(Vec::as_slice).ok_or("expected list")
}

fn string(v: &Value) -> Result<&str> {
    v.as_str().ok_or("expected string")
}

fn keys(v: &Value) -> Result<Vec<String>> {
    if v.is_null() {
        return Ok(Vec::new());
    }
    list(v)?.iter().map(|k| string(k).map(str::to_owned)).collect()
}

fn parse_table(t: &Value) -> Result<Elements> {
    let mut entries = Elements {
        table: t["table"].clone(),
        ..Default::default()
    };
    for (key, value) in t["items"].as_object().ok_or("missing items")? {
        let id = key.parse::<i64>().map_err(|_| "invalid element number")?;
        entries.items.insert(id, value.clone());
    }
    Ok(entries)
}

// Keep markers in the comparison only after the real element and table match.
fn normalize(parsed: Parsed, table: Option<&Elements>) -> Result<Value> {
    let mut result = parsed.to_json();
    if let Some(args) = result.get_mut("args").and_then(Value::as_object_mut)
        && args.contains_key("element")
    {
        let el = args["el"].as_i64().ok_or("missing element number")?;
        let table = table.ok_or("missing element table")?;
        if args.get("element") != table.get(el) || args.get("table") != Some(&table.table) {
            return Err("element binding differs");
        }
        args.insert("element".into(), json!("<el>"));
        args.insert("table".into(), json!("<table>"));
    }
    Ok(result)
}

fn parse_case(c: &Value, tables: &[Elements], stream: bool) -> Result<Value> {
    let table = match c["e"].as_u64() {
        Some(index) => Some(tables.get(index as usize).ok_or("bad table index")?),
        None => None,
    };
    let (w, h) = (c["w"].as_i64(), c["h"].as_i64());
    let windows = c["k"].as_bool().ok_or("bad platform flag")?;
    if !stream {
        let i = c["i"].as_i64().ok_or("missing line index")?;
        return match parse_line(string(&c["l"])?, w, h, i, table, windows) {
            Some(p) => normalize(p, table),
            None => Ok(Value::Null),
        };
    }
    let mut parser = LineParser::new(w, h, string(&c["space"])?, table.cloned(), windows)
        .map_err(|_| "unsupported parser settings")?;
    let mut outputs = Vec::new();
    for op in list(&c["ops"])? {
        let rows = match string(&op[0])? {
            "feed" => parser.feed(string(&op[1])?),
            "flush" => parser.flush(),
            _ => return Err("unknown stream instruction"),
        };
        outputs.push(rows.into_iter().map(|p| normalize(p, table)).collect::<Result<Vec<_>>>()?);
    }
    Ok(json!({"results": outputs, "count": parser.count, "prose": parser.prose}))
}

fn decision(v: Verdict) -> Value {
    json!([v.action.as_str(), v.reason])
}

fn gate_case(c: &Value) -> Result<Value> {
    let command = &c["c"];
    let cmd = Command {
        verb: string(&command["verb"])?.into(),
        text: command["text"].as_str().map(str::to_owned),
        keys: command.get("keys").map(keys).transpose()?,
        key: command["key"].as_str().map(str::to_owned),
        modifier: command["modifier"].as_bool(),
    };
    let platform = Platform::parse(string(&c["p"])?).ok_or("unknown platform")?;
    let mut rules = Rules::new(platform);
    rules.held = keys(&c["g"])?.into_iter().collect();
    let held = keys(&c["h"])?;
    let verdict = rules.rule_check(&cmd, &held).map(decision);
    let risk = rules.needs_risk_check(&cmd, &held);
    let ask = Verdict { action: Action::Confirm, reason: "risk 0.90 >= 0.5".into() };
    let off = rules.without_confirmations(&cmd, ask, &held);
    let closes = rules.closes(&cmd, &held);
    rules.mode = "off".into();
    Ok(json!({
        "verdict": verdict, "risk": risk, "offRisk": rules.needs_risk_check(&cmd, &held),
        "off": decision(off), "closes": closes
    }))
}

fn main() -> Result<()> {
    let input: Value = serde_json::from_reader(io::stdin().lock().take(32 * 1024 * 1024))
        .map_err(|_| "invalid input packet")?;
    let tables = list(&input["tables"])?.iter().map(parse_table).collect::<Result<Vec<_>>>()?;
    let parse = |name: &str, stream| {
        list(&input[name])?.iter().map(|c| parse_case(c, &tables, stream)).collect::<Result<Vec<_>>>()
    };
    let lines = parse("lines", false)?;
    let sessions = parse("sessions", true)?;
    let rules = list(&input["rules"])?.iter().map(gate_case).collect::<Result<Vec<_>>>()?;
    let output = json!({
        "schemaVersion": 1, "fixtureDigest": input["fixtureDigest"],
        "lines": lines, "sessions": sessions, "rules": rules
    });
    serde_json::to_writer(io::stdout().lock(), &output).map_err(|_| "cannot write observation")
}
