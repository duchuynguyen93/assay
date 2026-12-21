//! Rule check by scanning the crate's own source: no colour or size literals outside assay-ui, no
//! Vietnamese UI strings outside `texts*`, no `std::sync` locks. Adapted from
//! duchuynguyen93/timbre source_check.rs (MIT).

use std::path::{Path, PathBuf};

/// (file relative to src/, marker, reason) allowed as exceptions.
const EXCEPTIONS: &[(&str, &str, &str)] = &[];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// Drop a trailing comment (good enough: no "//" inside strings in this code).
fn code_part(line: &str) -> &str {
    let t = line.trim_start();
    if t.starts_with("//") {
        return "";
    }
    line.split("//").next().unwrap_or(line)
}

fn allowed(file: &str, needle: &str) -> bool {
    EXCEPTIONS
        .iter()
        .any(|(f, n, _)| *f == file && *n == needle)
}

/// A standalone `name(` call, not the tail of a longer name such as `rgb_to_hsla(`.
fn has_call(code: &str, name: &str) -> bool {
    let pat = format!("{name}(");
    code.match_indices(&pat).any(|(i, _)| {
        code[..i]
            .chars()
            .next_back()
            .is_none_or(|c| !(c.is_alphanumeric() || c == '_'))
    })
}

#[test]
fn no_literal_colors_sizes_or_ui_strings_outside_the_design_system() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    assert!(files.len() > 5, "no source found to scan");

    let mut problems = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(&src)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if rel == "source_check.rs" {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        for (n, line) in text.lines().enumerate() {
            // Tests sit at the end of a file: test data is not UI text.
            if line.trim() == "#[cfg(test)]" {
                break;
            }
            let code = code_part(line);
            let mut flag = |what: &str| {
                if !allowed(&rel, what) {
                    problems.push(format!("{rel}:{}: {what}: {}", n + 1, line.trim()));
                }
            };
            for call in ["rgb", "rgba", "hsla", "hsl"] {
                if has_call(code, call) {
                    flag(call);
                }
            }
            // px(<number>) literal
            for (i, _) in code.match_indices("px(") {
                let before_ok = code[..i]
                    .chars()
                    .next_back()
                    .is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
                let next = code[i + 3..].chars().next();
                if before_ok && next.is_some_and(|c| c.is_ascii_digit() || c == '-' || c == '.') {
                    flag("px(literal)");
                }
            }
            if code.contains("Mutex") || code.contains("RwLock") {
                flag("std::sync lock");
            }
            // Vietnamese or other non-ASCII UI text outside the texts module.
            if !rel.starts_with("texts") && code.contains('"') && !code.is_ascii() {
                flag("UI string outside texts");
            }
            // Colour constants built by hand outside the design system.
            if code.contains("0x") && code.contains("Hsla") {
                flag("hex colour");
            }
        }
    }
    assert!(problems.is_empty(), "violations:\n{}", problems.join("\n"));
}
