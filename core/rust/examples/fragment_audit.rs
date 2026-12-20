//! Offline comparison only. Never linked into Waves or sent over IPC.
use serde_json::{json, Value};
use std::{collections::HashSet, env, fs, process::ExitCode};

fn words(text: &str) -> Vec<String> {
    text.to_lowercase().replace(['\'', '’'], "")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty()).map(str::to_owned).collect()
}

// Match whole token spans across line breaks. Count a position once, even if
// multiple annotations cover it. Never pick an arbitrary chorus occurrence.
fn audit(reference: &Value, annotations: &Value) -> Result<Value, &'static str> {
    let lines = reference["lines"].as_array().ok_or("missing reference lines")?;
    let refs = annotations.get("response").unwrap_or(annotations)["referents"]
        .as_array().ok_or("missing referents")?;
    if let (Some(a), Some(b)) = (reference.get("slug"), annotations.get("slug")) {
        if a != b { return Err("recording identifiers differ"); }
    }
    let mut tokens = Vec::new();
    let mut ranges = Vec::new();
    for line in lines {
        let begin = tokens.len();
        tokens.extend(words(line["text"].as_str().ok_or("invalid reference text")?));
        if tokens.len() == begin { continue; }
        let start = line["startMs"].as_u64().or_else(|| line["start"].as_f64()
            .filter(|v| *v >= 0.0).map(|v| (v * 1000.0).round() as u64));
        ranges.push((begin..tokens.len(), start));
    }
    if ranges.is_empty() { return Err("empty reference"); }
    let mut reach = vec![0; tokens.len()];
    let mut possible = vec![false; tokens.len()];
    let mut vocabulary = HashSet::new();
    let mut ids = HashSet::new();
    let mut song = annotations["geniusSongId"].as_u64().or(reference["song_id"].as_u64());
    let (mut unique, mut ambiguous, mut absent, mut backwards) = (0, 0, 0, 0);
    let mut last = None;
    for item in refs {
        if item["isDescription"] == true || item["is_description"] == true { continue; }
        if let Some(id) = item["song_id"].as_u64() {
            if *song.get_or_insert(id) != id { return Err("mixed song IDs"); }
        }
        let fragment = words(item["fragment"].as_str().ok_or("invalid fragment")?);
        if fragment.is_empty() { continue; }
        if let Some(id) = item["referentId"].as_u64().or(item["id"].as_u64()) {
            if !ids.insert(id) { continue; }
        }
        vocabulary.extend(fragment.iter().cloned());
        let mut hits = tokens.windows(fragment.len()).enumerate()
            .filter_map(|(i, window)| (window == fragment.as_slice()).then_some(i));
        let Some(first) = hits.next() else { absent += 1; continue };
        possible[first..first + fragment.len()].fill(true);
        if let Some(second) = hits.next() {
            ambiguous += 1;
            for i in std::iter::once(second).chain(hits) {
                possible[i..i + fragment.len()].fill(true);
            }
        } else {
            unique += 1;
            if last.is_some_and(|i| first < i) { backwards += 1; }
            last = Some(first);
            // Track the furthest end of a unique span covering each token.
            let end = first + fragment.len();
            for slot in &mut reach[first..end] { *slot = (*slot).max(end); }
        }
    }
    let mut verified = Vec::new();
    let mut optimistic = 0;
    let mut timed = 0;
    let mut joined = 0;
    for (i, (range, start)) in ranges.iter().enumerate() {
        if possible[range.clone()].iter().all(|v| *v) { optimistic += 1; }
        if reach[range.clone()].iter().all(|v| *v > 0) {
            if reach[range.start] < range.end { joined += 1; }
            verified.push(json!({"line":i+1, "startMs":start}));
            if start.is_some() { timed += 1; }
        }
    }
    let absent_words = tokens.iter().filter(|word| !vocabulary.contains(*word)).count();
    Ok(json!({"absentWords":absent_words, "lines":ranges.len(), "covered":verified.len(), "optimistic":optimistic,
        "timed":timed, "joined":joined, "unique":unique, "ambiguous":ambiguous, "unmatched":absent,
        "backwards":backwards, "matchedLines":verified}))
}

fn read(path: &std::ffi::OsStr) -> Result<Value, &'static str> {
    let bytes = fs::read(path).map_err(|_| "cannot read input")?;
    serde_json::from_slice(&bytes).map_err(|_| "invalid JSON")
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.is_empty() || args.len() % 2 != 0 {
        eprintln!("Expected pairs of reference.json and annotations.json");
        return ExitCode::FAILURE;
    }
    for (i, pair) in args.chunks_exact(2).enumerate() {
        let result = read(&pair[0]).and_then(|r| audit(&r, &read(&pair[1])?));
        match result {
            Ok(report) => println!("{report}"),
            Err(reason) => {
                eprintln!("Pair {} failed: {reason}", i+1);
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reordered_overlapping_fragments_and_duplicate_ids() {
        let r = json!({"lines":[{"text":"Dawn’s first light","start":1.25},
            {"text":"opens the gate","startMs":4000}]});
        let a = json!({"response":{"referents":[
            {"id":3,"fragment":"the gate"},
            {"id":4,"fragment":"Dawn's first\nlight opens the"},
            {"id":3,"fragment":"opens the gate"}]}});
        let v = audit(&r,&a).unwrap();
        assert_eq!(v["covered"],2);
        assert_eq!(v["unique"],2);
        assert_eq!(v["joined"],1);
        assert_eq!(v["backwards"],1);
        assert_eq!(v["matchedLines"],json!([{"line":1,"startMs":1250},{"line":2,"startMs":4000}]));
        assert!(!v.to_string().contains("gate"));
    }

    #[test]
    fn repeated_chorus_and_incomplete_lines_are_not_guessed() {
        let r = json!({"lines":[{"text":"go home"},{"text":"at noon"},{"text":"go home"}]});
        let a = json!({"referents":[{"fragment":"go home"},{"fragment":"at"},
            {"fragment":"noon","isDescription":true},{"fragment":"afternoon"}]});
        let v = audit(&r,&a).unwrap();
        assert_eq!(v["covered"],0);
        assert_eq!(v["optimistic"],2);
        assert_eq!(v["ambiguous"],1);
        assert_eq!(v["absentWords"],1);
        assert_eq!(v["unmatched"],1);
    }

    #[test]
    fn context_disambiguates_repeats_without_inventing_time() {
        let r = json!({"lines":[{"text":"go home"},{"text":"at noon"},{"text":"go home"}]});
        let a = json!({"referents":[{"fragment":"at noon go home"}]});
        let v = audit(&r,&a).unwrap();
        assert_eq!(v["covered"],2);
        assert_eq!(v["timed"],0);
        assert!(v["matchedLines"][0]["startMs"].is_null());
        assert!(audit(&r,&json!({"referents":[{"song_id":1,"fragment":"a"},
            {"song_id":2,"fragment":"b"}]})).is_err());
        assert!(audit(&json!({"lines":[]}), &a).is_err());
    }
}
