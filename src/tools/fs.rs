use crate::tools::ToolContext;
use crate::types::ToolResult;
use anyhow::{Context, Result, bail};
use regex::Regex;
use serde::Deserialize;
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::Path;
use walkdir::{DirEntry, WalkDir};

#[derive(Debug, Deserialize)]
struct PathArg {
    path: String,
}

#[derive(Debug, Deserialize)]
struct WriteFileArgs {
    path: String,
    content: String,
}

#[derive(Debug, Deserialize)]
struct EditFileArgs {
    path: String,
    find: String,
    replace: String,
    #[serde(default)]
    replace_all: bool,
}

#[derive(Debug, Deserialize)]
struct ReplaceLineArgs {
    path: String,
    #[serde(
        alias = "find",
        alias = "match",
        alias = "text",
        alias = "line_contains"
    )]
    contains: Option<String>,
    line_number: Option<usize>,
    #[serde(alias = "replacement", alias = "new", alias = "content")]
    replace: String,
    #[serde(default)]
    replace_all: bool,
}

#[derive(Debug, Deserialize)]
struct GrepArgs {
    pattern: String,
    #[serde(default = "default_dot")]
    path: String,
}

fn default_dot() -> String {
    ".".to_string()
}

pub fn list_dir(ctx: &ToolContext, args: Value) -> Result<ToolResult> {
    let args: PathArg = serde_json::from_value(args).context("invalid list_dir args")?;
    let path = ctx.resolve_existing(&args.path)?;
    if !path.is_dir() {
        bail!("path is not a directory: {}", ctx.display_path(&path));
    }

    let mut rows = Vec::new();
    for entry in fs::read_dir(&path).with_context(|| format!("failed to read {}", args.path))? {
        let entry = entry?;
        let metadata = entry.metadata()?;
        let file_name = entry.file_name().to_string_lossy().to_string();
        let kind = if metadata.is_dir() {
            "dir "
        } else if metadata.is_file() {
            "file"
        } else {
            "other"
        };
        let suffix = if metadata.is_dir() { "/" } else { "" };
        rows.push(format!("{kind} {:>8} {file_name}{suffix}", metadata.len()));
    }
    rows.sort();

    let mut output = format!("Listing {}:\n", ctx.display_path(&path));
    if rows.is_empty() {
        output.push_str("(empty)");
    } else {
        output.push_str(&rows.join("\n"));
    }
    Ok(ToolResult::success(output))
}

pub fn read_file(ctx: &ToolContext, args: Value) -> Result<ToolResult> {
    let args: PathArg = serde_json::from_value(args).context("invalid read_file args")?;
    let path = ctx.resolve_existing(&args.path)?;
    if !path.is_file() {
        bail!("path is not a file: {}", ctx.display_path(&path));
    }

    let mut file = fs::File::open(&path)
        .with_context(|| format!("failed to open {}", ctx.display_path(&path)))?;
    let mut bytes = Vec::new();
    file.by_ref()
        .take((ctx.read_limit() + 1) as u64)
        .read_to_end(&mut bytes)?;

    if bytes.contains(&0) {
        bail!("refusing to read binary file: {}", ctx.display_path(&path));
    }

    let truncated = bytes.len() > ctx.read_limit();
    if truncated {
        bytes.truncate(ctx.read_limit());
    }

    let mut text = String::from_utf8(bytes)
        .with_context(|| format!("file is not valid UTF-8: {}", ctx.display_path(&path)))?;
    if is_env_file(&path) {
        text = redact_env_like_content(&text);
    }

    if truncated {
        text.push_str("\n\n[warning: file output truncated]");
    }

    Ok(ToolResult::success(text))
}

pub fn create_dir(ctx: &ToolContext, args: Value) -> Result<ToolResult> {
    let args: PathArg = serde_json::from_value(args).context("invalid create_dir args")?;
    let path = ctx.resolve_for_write(&args.path)?;

    if path.exists() {
        if path.is_dir() {
            return Ok(ToolResult::success(format!(
                "directory already exists: {}",
                ctx.display_path(&path)
            )));
        }
        bail!(
            "path exists and is not a directory: {}",
            ctx.display_path(&path)
        );
    }

    if ctx.dry_run() {
        return Ok(ToolResult::success(format!(
            "dry run: would create directory {}",
            ctx.display_path(&path)
        )));
    }

    fs::create_dir_all(&path)
        .with_context(|| format!("failed to create directory {}", ctx.display_path(&path)))?;
    Ok(ToolResult::success(format!(
        "created directory {}",
        ctx.display_path(&path)
    )))
}

pub fn delete_file(ctx: &ToolContext, args: Value) -> Result<ToolResult> {
    let args: PathArg = serde_json::from_value(args).context("invalid delete_file args")?;
    let path = ctx.resolve_existing(&args.path)?;
    if !path.is_file() {
        bail!("path is not a file: {}", ctx.display_path(&path));
    }

    if !ctx.dry_run() {
        let approved = ctx.require_approval(&format!(
            "The agent wants to delete: {}",
            ctx.display_path(&path)
        ))?;
        if !approved {
            return Ok(ToolResult::failure("delete_file was not approved"));
        }
    }

    if ctx.dry_run() {
        return Ok(ToolResult::success(format!(
            "dry run: would delete {}",
            ctx.display_path(&path)
        )));
    }

    fs::remove_file(&path)
        .with_context(|| format!("failed to delete {}", ctx.display_path(&path)))?;
    Ok(ToolResult::success(format!(
        "deleted {}",
        ctx.display_path(&path)
    )))
}

pub fn write_file(ctx: &ToolContext, args: Value) -> Result<ToolResult> {
    let args: WriteFileArgs = serde_json::from_value(args).context("invalid write_file args")?;
    let path = ctx.resolve_for_write(&args.path)?;
    let existed = path.exists();

    if existed && !ctx.dry_run() {
        let approved = ctx.require_approval(&format!(
            "The agent wants to overwrite: {}",
            ctx.display_path(&path)
        ))?;
        if !approved {
            return Ok(ToolResult::failure("write_file was not approved"));
        }
    }

    if ctx.dry_run() {
        let action = if existed { "overwrite" } else { "create" };
        return Ok(ToolResult::success(format!(
            "dry run: would {action} {} ({} bytes)",
            ctx.display_path(&path),
            args.content.len()
        )));
    }

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create parent directory {}", parent.display()))?;
    }

    fs::write(&path, args.content.as_bytes())
        .with_context(|| format!("failed to write {}", ctx.display_path(&path)))?;
    Ok(ToolResult::success(format!(
        "wrote {} ({} bytes)",
        ctx.display_path(&path),
        args.content.len()
    )))
}

pub fn edit_file(ctx: &ToolContext, args: Value) -> Result<ToolResult> {
    let args: EditFileArgs = serde_json::from_value(args).context("invalid edit_file args")?;
    if args.find.is_empty() {
        bail!("find text must not be empty");
    }

    let path = ctx.resolve_existing(&args.path)?;
    if !path.is_file() {
        bail!("path is not a file: {}", ctx.display_path(&path));
    }

    let content = fs::read_to_string(&path)
        .with_context(|| format!("failed to read {}", ctx.display_path(&path)))?;
    let matches = content.matches(&args.find).count();
    if matches == 0 {
        bail!("find text was not found in {}", ctx.display_path(&path));
    }
    if matches > 1 && !args.replace_all {
        bail!(
            "find text matched {matches} times in {}; set replace_all to true to replace all matches",
            ctx.display_path(&path)
        );
    }

    let updated = if args.replace_all {
        content.replace(&args.find, &args.replace)
    } else {
        content.replacen(&args.find, &args.replace, 1)
    };

    if ctx.dry_run() {
        return Ok(ToolResult::success(format!(
            "dry run: would edit {} ({matches} replacement{})",
            ctx.display_path(&path),
            plural(matches)
        )));
    }

    fs::write(&path, updated.as_bytes())
        .with_context(|| format!("failed to write {}", ctx.display_path(&path)))?;
    Ok(ToolResult::success(format!(
        "edited {} ({matches} replacement{})",
        ctx.display_path(&path),
        plural(matches)
    )))
}

pub fn replace_line(ctx: &ToolContext, args: Value) -> Result<ToolResult> {
    let args = parse_replace_line_args(args)?;
    if args.replace.contains('\n') || args.replace.contains('\r') {
        bail!(
            "replace_line replacement must be a single line; use write_file to replace a whole file"
        );
    }

    let path = ctx.resolve_existing(&args.path)?;
    if !path.is_file() {
        bail!("path is not a file: {}", ctx.display_path(&path));
    }

    let content = fs::read_to_string(&path)
        .with_context(|| format!("failed to read {}", ctx.display_path(&path)))?;
    let newline = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let trailing_newline = content.ends_with('\n');
    let lines = content.lines().collect::<Vec<_>>();
    let matching_indexes = if let Some(line_number) = args.line_number {
        if line_number == 0 || line_number > lines.len() {
            bail!(
                "line_number {line_number} is outside {} line{} in {}",
                lines.len(),
                plural(lines.len()),
                ctx.display_path(&path)
            );
        }
        vec![line_number - 1]
    } else if let Some(contains) = args.contains.as_deref() {
        if contains.is_empty() {
            bail!("contains text must not be empty");
        }
        let matching_indexes = find_matching_line_indexes(&lines, contains);
        if matching_indexes.is_empty() {
            bail!("contains text was not found in {}", ctx.display_path(&path));
        }
        matching_indexes
    } else {
        bail!("replace_line needs contains text or line_number");
    };
    if matching_indexes.len() > 1 && !args.replace_all {
        bail!(
            "contains text matched multiple lines in {}; set replace_all to true to replace all matching lines",
            ctx.display_path(&path)
        );
    }

    let mut replacements = 0usize;
    let mut updated_lines = Vec::new();

    for (index, line) in lines.iter().enumerate() {
        if matching_indexes.contains(&index) {
            replacements += 1;
            let indent = line
                .chars()
                .take_while(|ch| ch.is_whitespace())
                .collect::<String>();
            updated_lines.push(format!("{indent}{}", args.replace));
        } else {
            updated_lines.push(line.to_string());
        }
    }

    let mut updated = updated_lines.join(newline);
    if trailing_newline {
        updated.push_str(newline);
    }

    if ctx.dry_run() {
        return Ok(ToolResult::success(format!(
            "dry run: would replace {replacements} line{} in {}",
            plural(replacements),
            ctx.display_path(&path)
        )));
    }

    fs::write(&path, updated.as_bytes())
        .with_context(|| format!("failed to write {}", ctx.display_path(&path)))?;
    Ok(ToolResult::success(format!(
        "replaced {replacements} line{} in {}",
        plural(replacements),
        ctx.display_path(&path)
    )))
}

fn parse_replace_line_args(args: Value) -> Result<ReplaceLineArgs> {
    let object = args
        .as_object()
        .context("invalid replace_line args: expected object")?;
    let path = string_arg(object, &["path"])?;
    let contains = optional_string_arg(
        object,
        &[
            "contains",
            "contains_text",
            "containsText",
            "find",
            "find_text",
            "findText",
            "match",
            "text",
            "line_contains",
            "lineContains",
            "line_text",
            "lineText",
            "line",
            "old",
            "old_text",
            "oldText",
            "old_line",
            "oldLine",
            "target",
            "pattern",
            "search",
            "search_text",
            "searchText",
            "query",
            "substring",
            "from",
        ],
    );
    let line_number = optional_usize_arg(
        object,
        &[
            "line_number",
            "lineNumber",
            "line_no",
            "lineNo",
            "line_num",
            "lineNum",
            "line",
            "row",
            "index",
        ],
    )?;
    if contains.is_none() && line_number.is_none() {
        bail!(
            "invalid replace_line args: missing contains text or line_number; received keys: {}",
            received_keys(object)
        );
    }
    let replace = string_arg(
        object,
        &[
            "replace",
            "replacement",
            "new",
            "new_text",
            "new_content",
            "newText",
            "new_line",
            "newLine",
            "content",
            "with",
            "value",
            "to",
            "output",
        ],
    )?;
    let replace_all = object
        .get("replace_all")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    Ok(ReplaceLineArgs {
        path,
        contains,
        line_number,
        replace,
        replace_all,
    })
}

fn string_arg(object: &serde_json::Map<String, Value>, names: &[&str]) -> Result<String> {
    for name in names {
        if let Some(value) = object.get(*name) {
            if let Some(value) = value.as_str() {
                return Ok(value.to_string());
            }
            bail!("invalid replace_line args: {name} must be a string");
        }
    }

    bail!(
        "invalid replace_line args: missing one of {}; received keys: {}",
        names.join(", "),
        received_keys(object)
    );
}

fn optional_string_arg(object: &serde_json::Map<String, Value>, names: &[&str]) -> Option<String> {
    names
        .iter()
        .filter_map(|name| object.get(*name))
        .find_map(Value::as_str)
        .map(ToString::to_string)
}

fn optional_usize_arg(
    object: &serde_json::Map<String, Value>,
    names: &[&str],
) -> Result<Option<usize>> {
    for name in names {
        let Some(value) = object.get(*name) else {
            continue;
        };
        if let Some(number) = value.as_u64() {
            return usize::try_from(number)
                .map(Some)
                .context("line number is too large");
        }
        if let Some(text) = value.as_str() {
            let parsed = text.parse::<usize>().with_context(|| {
                format!("invalid replace_line args: {name} must be a line number")
            })?;
            return Ok(Some(parsed));
        }
    }
    Ok(None)
}

fn received_keys(object: &serde_json::Map<String, Value>) -> String {
    let mut keys = object.keys().cloned().collect::<Vec<_>>();
    keys.sort();
    if keys.is_empty() {
        "(none)".to_string()
    } else {
        keys.join(", ")
    }
}

fn find_matching_line_indexes(lines: &[&str], contains: &str) -> Vec<usize> {
    let exact = lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| line.contains(contains).then_some(index))
        .collect::<Vec<_>>();
    if !exact.is_empty() {
        return exact;
    }

    let needle = contains.to_ascii_lowercase();
    let case_insensitive = lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| line.to_ascii_lowercase().contains(&needle).then_some(index))
        .collect::<Vec<_>>();
    if !case_insensitive.is_empty() {
        return case_insensitive;
    }

    let tokens = contains
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|token| token.len() >= 3)
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>();
    if tokens.len() < 2 {
        return Vec::new();
    }

    let mut scored = lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| {
            let lower = line.to_ascii_lowercase();
            let score = tokens
                .iter()
                .filter(|token| lower.contains(token.as_str()))
                .count();
            (score >= 2).then_some((index, score))
        })
        .collect::<Vec<_>>();
    scored.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));

    let Some((_, best_score)) = scored.first().copied() else {
        return Vec::new();
    };
    scored
        .into_iter()
        .filter_map(|(index, score)| (score == best_score).then_some(index))
        .collect()
}

pub fn grep(ctx: &ToolContext, args: Value) -> Result<ToolResult> {
    let args: GrepArgs = serde_json::from_value(args).context("invalid grep args")?;
    let start = ctx.resolve_existing(&args.path)?;
    let regex = Regex::new(&args.pattern).context("invalid regex pattern")?;
    let mut matches = Vec::new();

    let walker = WalkDir::new(&start)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| !is_ignored_entry(entry));

    for entry in walker {
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => continue,
        };
        if !entry.file_type().is_file() {
            continue;
        }
        let bytes = match fs::read(entry.path()) {
            Ok(bytes) => bytes,
            Err(_) => continue,
        };
        if bytes.contains(&0) {
            continue;
        }
        let text = match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(_) => continue,
        };
        for (index, line) in text.lines().enumerate() {
            if regex.is_match(line) {
                matches.push(format!(
                    "{}:{}:{}",
                    ctx.display_path(entry.path()),
                    index + 1,
                    line
                ));
                if matches.len() >= ctx.grep_limit() {
                    let mut output = matches.join("\n");
                    output.push_str("\n[warning: grep result limit reached]");
                    return Ok(ToolResult::success(output));
                }
            }
        }
    }

    if matches.is_empty() {
        Ok(ToolResult::success("no matches".to_string()))
    } else {
        Ok(ToolResult::success(matches.join("\n")))
    }
}

pub fn file_exists(ctx: &ToolContext, args: Value) -> Result<ToolResult> {
    let args: PathArg = serde_json::from_value(args).context("invalid file_exists args")?;
    let path = match ctx.resolve_for_write(&args.path) {
        Ok(path) => path,
        Err(error) => return Ok(ToolResult::failure(error.to_string())),
    };
    let exists = path.exists();
    let kind = if path.is_dir() {
        "directory"
    } else if path.is_file() {
        "file"
    } else if exists {
        "other"
    } else {
        "missing"
    };
    Ok(ToolResult::success(format!(
        "{} exists: {exists} ({kind})",
        ctx.display_path(&path)
    )))
}

fn is_ignored_entry(entry: &DirEntry) -> bool {
    let name = entry.file_name().to_string_lossy();
    matches!(
        name.as_ref(),
        ".git" | "node_modules" | ".next" | "dist" | "build" | "target" | ".venv" | "__pycache__"
    )
}

fn is_env_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name == ".env" || name.starts_with(".env."))
}

fn redact_env_like_content(input: &str) -> String {
    input
        .lines()
        .map(|line| {
            let Some((key, _value)) = line.split_once('=') else {
                return line.to_string();
            };
            let upper = key.to_ascii_uppercase();
            if [
                "SECRET",
                "TOKEN",
                "KEY",
                "PASSWORD",
                "PRIVATE",
                "CREDENTIAL",
            ]
            .iter()
            .any(|needle| upper.contains(needle))
            {
                format!("{key}=<redacted>")
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}
