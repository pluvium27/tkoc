//! `--mcp`: Model Context Protocol server over stdin/stdout.
//!
//! The MCP transport is newline-delimited JSON-RPC.  Nothing except MCP
//! messages is written to stdout; diagnostics and tokenizer download progress
//! go to stderr.  Both the legacy `initialize` handshake (2025-11-25 and
//! earlier) and the stateless 2026-07-28 flow (`server/discover` plus
//! per-request `_meta`) are supported.

use super::args::{Format, Options, Vcs, DEFAULT_MAX_FILE_BYTES, MIB, VERSION};
use super::{load_tokenizers, remote, run_with, NamedTokenizer};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::sync::Arc;

const DEFAULT_TOKENIZER: &str = "deepseek-v4.1-flash";
const DEFAULT_PATH: &str = "/cwd";
const PROTOCOL_VERSIONS: [&str; 5] = [
    "2026-07-28",
    "2025-11-25",
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
];
const MAX_CACHED_TOKENIZER_SETS: usize = 8;

const INSTRUCTIONS: &str = concat!(
    "tkoc counts LLM tokens without loading file contents into your context. ",
    "Use count_tokens for files/directories and count_text for a literal text snippet. ",
    "Paths live in the WASI sandbox: with the recommended `--volume .:/cwd` mount, ",
    "pass /cwd/... paths; count_tokens defaults to /cwd when paths is omitted. ",
    "Tokenizers default to deepseek-v4.1-flash; list_tokenizers shows the site catalog. ",
    "Fetching the catalog or a tokenizer from the site needs wasmer --net."
);

enum ToolError {
    InvalidParams(String),
    Failed(String),
}

#[derive(Deserialize)]
struct CountTokensArgs {
    #[serde(default)]
    paths: Vec<String>,
    #[serde(default)]
    tokenizers: Vec<String>,
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    by_file: bool,
    #[serde(default)]
    by_file_by_lang: bool,
    #[serde(default)]
    exclude_dirs: Vec<String>,
    #[serde(default)]
    exclude_exts: Vec<String>,
    #[serde(default)]
    include_exts: Vec<String>,
    #[serde(default)]
    exclude_langs: Vec<String>,
    #[serde(default)]
    include_langs: Vec<String>,
    #[serde(default)]
    no_gitignore: bool,
    #[serde(default)]
    include_git: bool,
    #[serde(default)]
    include_submodules: bool,
    #[serde(default)]
    vcs: Option<String>,
    #[serde(default)]
    max_file_size: Option<f64>,
}

#[derive(Deserialize)]
struct CountTextArgs {
    text: String,
    #[serde(default)]
    tokenizers: Vec<String>,
}

struct Server {
    tokenizer_sets: Vec<(Vec<String>, Arc<Vec<NamedTokenizer>>)>,
}

impl Server {
    fn new() -> Self {
        Self {
            tokenizer_sets: Vec::new(),
        }
    }

    /// Tokenizer cache keyed by the exact requested spec list.  A long-lived
    /// MCP process would otherwise re-download and re-parse tokenizers on
    /// every call.
    fn tokenizers_for(&mut self, specs: &[String]) -> Result<Arc<Vec<NamedTokenizer>>, String> {
        let specs = if specs.is_empty() {
            vec![DEFAULT_TOKENIZER.to_string()]
        } else {
            specs.to_vec()
        };
        if specs.iter().any(|spec| spec == "interactive") {
            return Err(
                "tokenizer 'interactive' is not available in MCP mode; call list_tokenizers and pass model names"
                    .to_string(),
            );
        }
        if let Some((_, cached)) = self
            .tokenizer_sets
            .iter()
            .find(|(key, _)| key == &specs)
        {
            return Ok(cached.clone());
        }
        let loaded = Arc::new(load_tokenizers(&specs)?);
        if self.tokenizer_sets.len() >= MAX_CACHED_TOKENIZER_SETS {
            self.tokenizer_sets.remove(0);
        }
        self.tokenizer_sets.push((specs, loaded.clone()));
        Ok(loaded)
    }

    fn handle(&mut self, line: &str) -> Option<Value> {
        let message: Value = match serde_json::from_str(line) {
            Ok(value) => value,
            Err(_) => return Some(error_response(Value::Null, -32700, "Parse error", None)),
        };
        let Some(request) = message.as_object() else {
            return Some(error_response(Value::Null, -32600, "Invalid Request", None));
        };
        if let Some(id) = request.get("id") {
            if !matches!(id, Value::String(_) | Value::Number(_) | Value::Null) {
                return Some(error_response(Value::Null, -32600, "Invalid Request", None));
            }
        }
        let id = request.get("id").cloned();
        let method = request.get("method").and_then(Value::as_str);
        let params = request.get("params").cloned().unwrap_or(Value::Null);
        if request.get("jsonrpc").and_then(Value::as_str) != Some("2.0") || method.is_none() {
            return id.map(|id| error_response(id, -32600, "Invalid Request", None));
        }
        let method = method.unwrap();
        let version = params
            .get("_meta")
            .and_then(|meta| meta.get("io.modelcontextprotocol/protocolVersion"))
            .and_then(Value::as_str);
        if let Some(version) = version {
            if !PROTOCOL_VERSIONS.contains(&version) {
                let id = id?;
                return Some(error_response(
                    id,
                    -32022,
                    "Unsupported protocol version",
                    Some(json!({"supported": PROTOCOL_VERSIONS, "requested": version})),
                ));
            }
        }
        if method == "initialize" {
            let id = id?;
            let requested = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("2025-06-18");
            let protocol_version = if PROTOCOL_VERSIONS.contains(&requested) {
                requested
            } else {
                "2025-11-25"
            };
            let result = json!({
                "protocolVersion": protocol_version,
                "capabilities": {"tools": {}},
                "serverInfo": server_info(),
                "instructions": INSTRUCTIONS,
            });
            return Some(result_response(id, result));
        }
        if method.starts_with("notifications/") {
            return None;
        }
        // Requests only; a notification (no id) never gets a response.
        let id = id?;
        let modern = version.is_some();
        match method {
            "server/discover" => {
                let result = json!({
                    "supportedVersions": PROTOCOL_VERSIONS,
                    "capabilities": {"tools": {}},
                    "instructions": INSTRUCTIONS,
                });
                Some(result_response(id, with_modern_meta(result, true)))
            }
            "ping" => Some(result_response(id, with_modern_meta(json!({}), modern))),
            "tools/list" => Some(result_response(
                id,
                with_modern_meta(json!({"tools": tools()}), modern),
            )),
            "tools/call" => {
                let Some(name) = params.get("name").and_then(Value::as_str) else {
                    return Some(error_response(id, -32602, "Invalid params: missing tool name", None));
                };
                let arguments = match params.get("arguments") {
                    None | Some(Value::Null) => json!({}),
                    Some(value) if value.is_object() => value.clone(),
                    Some(_) => {
                        return Some(error_response(
                            id,
                            -32602,
                            "Invalid params: arguments must be an object",
                            None,
                        ));
                    }
                };
                match self.call_tool(name, &arguments) {
                    Ok(result) => Some(result_response(id, with_modern_meta(result, modern))),
                    Err(ToolError::InvalidParams(message)) => {
                        Some(error_response(id, -32602, &message, None))
                    }
                    Err(ToolError::Failed(message)) => Some(result_response(
                        id,
                        with_modern_meta(tool_failure(&message), modern),
                    )),
                }
            }
            _ => Some(error_response(id, -32601, "Method not found", None)),
        }
    }

    fn call_tool(&mut self, name: &str, arguments: &Value) -> Result<Value, ToolError> {
        match name {
            "count_tokens" => self.count_tokens(arguments),
            "count_text" => self.count_text(arguments),
            "list_tokenizers" => self.list_tokenizers(),
            other => Err(ToolError::InvalidParams(format!("Unknown tool: {other}"))),
        }
    }

    fn count_tokens(&mut self, arguments: &Value) -> Result<Value, ToolError> {
        let mut args: CountTokensArgs = serde_json::from_value(arguments.clone())
            .map_err(|error| ToolError::InvalidParams(format!("invalid count_tokens arguments: {error}")))?;
        if args.paths.is_empty() {
            args.paths.push(DEFAULT_PATH.to_string());
        }
        if args.paths.iter().any(|path| path.trim().is_empty()) {
            return Err(ToolError::InvalidParams(
                "paths must not contain empty strings".to_string(),
            ));
        }
        let format = match args.format.as_deref() {
            None => Format::Json,
            Some(value) => Format::parse(value).ok_or_else(|| {
                ToolError::InvalidParams(format!(
                    "unknown format {value:?} (expected cloc, markdown, html, csv, or json)"
                ))
            })?,
        };
        let tokenizer_specs = if args.tokenizers.is_empty() {
            vec![DEFAULT_TOKENIZER.to_string()]
        } else {
            args.tokenizers.clone()
        };
        let tokenizers = self.tokenizers_for(&tokenizer_specs).map_err(ToolError::Failed)?;
        let max_file_size = parse_max_file_size(args.max_file_size).map_err(ToolError::InvalidParams)?;
        let vcs = parse_vcs(args.vcs.as_deref()).map_err(ToolError::InvalidParams)?;
        let mut options = Options::default();
        options.paths = args.paths;
        options.tokenizers = tokenizer_specs;
        options.format = format;
        options.by_file = args.by_file;
        options.by_file_by_lang = args.by_file_by_lang;
        options.no_gitignore = args.no_gitignore;
        options.include_git = args.include_git;
        options.excludes = split_values(&args.exclude_dirs);
        options.exclude_exts = normalized_exts(&args.exclude_exts);
        options.include_exts = normalized_exts(&args.include_exts);
        options.exclude_langs = lower_values(&args.exclude_langs);
        options.include_langs = lower_values(&args.include_langs);
        options.include_submodules = args.include_submodules;
        options.vcs = vcs;
        options.max_file_size = max_file_size;
        let output = run_with(&options, tokenizers.as_slice()).map_err(ToolError::Failed)?;
        Ok(text_result(&output.rendered, &output.warnings))
    }

    fn count_text(&mut self, arguments: &Value) -> Result<Value, ToolError> {
        let args: CountTextArgs = serde_json::from_value(arguments.clone())
            .map_err(|error| ToolError::InvalidParams(format!("invalid count_text arguments: {error}")))?;
        let tokenizer_specs = if args.tokenizers.is_empty() {
            vec![DEFAULT_TOKENIZER.to_string()]
        } else {
            args.tokenizers
        };
        let tokenizers = self.tokenizers_for(&tokenizer_specs).map_err(ToolError::Failed)?;
        let bytes = args.text.len();
        let counts: Vec<Value> = tokenizers
            .iter()
            .map(|tokenizer| {
                json!({
                    "tokenizer": tokenizer.name,
                    "tokens": tokenizer.counter.count(args.text.as_bytes()),
                })
            })
            .collect();
        let payload = json!({"bytes": bytes, "counts": counts});
        let text = serde_json::to_string_pretty(&payload)
            .map_err(|error| ToolError::Failed(error.to_string()))?;
        Ok(text_result(&text, &[]))
    }

    fn list_tokenizers(&self) -> Result<Value, ToolError> {
        let catalog = remote::load_catalog().map_err(ToolError::Failed)?;
        let providers: Vec<Value> = catalog
            .providers
            .iter()
            .map(|provider| {
                let models: Vec<Value> = provider
                    .models
                    .iter()
                    .map(|model| {
                        json!({
                            "id": model.id,
                            "name": model.name,
                            "defaultChecked": model.default_checked,
                        })
                    })
                    .collect();
                json!({"name": provider.name, "models": models})
            })
            .collect();
        let payload = json!({
            "site": remote::site(),
            "defaultTokenizer": DEFAULT_TOKENIZER,
            "providers": providers,
        });
        let text = serde_json::to_string_pretty(&payload)
            .map_err(|error| ToolError::Failed(error.to_string()))?;
        Ok(text_result(&text, &[]))
    }
}

pub fn run() -> i32 {
    let mut server = Server::new();
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let stdout = io::stdout();
    let mut output = stdout.lock();
    let mut line = String::new();
    loop {
        line.clear();
        match input.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(error) => {
                eprintln!("tkoc: mcp: cannot read stdin: {error}");
                return 1;
            }
        }
        let message = line.trim_end_matches(['\r', '\n']);
        if message.trim().is_empty() {
            continue;
        }
        let Some(response) = server.handle(message) else {
            continue;
        };
        let text = match serde_json::to_string(&response) {
            Ok(text) => text,
            Err(error) => {
                eprintln!("tkoc: mcp: cannot encode response: {error}");
                return 1;
            }
        };
        if let Err(error) = output.write_all(text.as_bytes())
            .and_then(|_| output.write_all(b"\n"))
            .and_then(|_| output.flush())
        {
            eprintln!("tkoc: mcp: cannot write stdout: {error}");
            return 1;
        }
    }
    0
}

fn server_info() -> Value {
    json!({"name": "tkoc", "version": VERSION})
}

fn with_modern_meta(mut result: Value, modern: bool) -> Value {
    if modern {
        if let Some(object) = result.as_object_mut() {
            object.insert("resultType".to_string(), json!("complete"));
            let meta = object.entry("_meta").or_insert_with(|| json!({}));
            if let Some(meta) = meta.as_object_mut() {
                meta.insert(
                    "io.modelcontextprotocol/serverInfo".to_string(),
                    server_info(),
                );
            }
        }
    }
    result
}

fn result_response(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn error_response(id: Value, code: i64, message: &str, data: Option<Value>) -> Value {
    let mut error = json!({"code": code, "message": message});
    if let Some(data) = data {
        error["data"] = data;
    }
    json!({"jsonrpc": "2.0", "id": id, "error": error})
}

fn text_result(text: &str, warnings: &[String]) -> Value {
    let mut content = vec![json!({"type": "text", "text": text})];
    if !warnings.is_empty() {
        let warnings = warnings
            .iter()
            .map(|warning| format!("- {warning}"))
            .collect::<Vec<_>>()
            .join("\n");
        content.push(json!({"type": "text", "text": format!("tkoc warnings:\n{warnings}")}));
    }
    json!({"content": content, "isError": false})
}

fn tool_failure(message: &str) -> Value {
    json!({
        "content": [{"type": "text", "text": format!("tkoc: {message}")}],
        "isError": true,
    })
}

fn string_array(description: &str) -> Value {
    json!({"type": "array", "items": {"type": "string"}, "description": description})
}

fn tools() -> Vec<Value> {
    vec![
        json!({
            "name": "count_tokens",
            "title": "Count tokens in files",
            "description": "Count LLM tokens in files or directories with tkoc. Returns tkoc's report (JSON by default) without returning file contents. Paths are inside the WASI sandbox; with --volume .:/cwd pass paths like /cwd/src, or omit paths to count /cwd.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "paths": string_array("Files or directories inside the WASI sandbox. Defaults to /cwd. With the recommended --volume .:/cwd mount, pass paths like /cwd/src/main.go."),
                    "tokenizers": string_array("Tokenizer model ids/names from list_tokenizers, local tokenizer paths, or http(s) URLs. Defaults to deepseek-v4.1-flash. The interactive tokenizer is not available in MCP mode."),
                    "format": {"type": "string", "enum": ["json", "cloc", "markdown", "html", "csv"], "default": "json", "description": "Report format; JSON is the default."},
                    "by_file": {"type": "boolean", "description": "Report every counted file instead of aggregating by language."},
                    "by_file_by_lang": {"type": "boolean", "description": "Report both per-file and per-language tables; wins over by_file."},
                    "exclude_dirs": string_array("Directory names to skip at any depth (like --exclude-dir). Items may be comma-separated."),
                    "exclude_exts": string_array("Extensions to exclude (case-insensitive, leading dot optional). Items may be comma-separated."),
                    "include_exts": string_array("When non-empty, count only these extensions (case-insensitive, leading dot optional)."),
                    "exclude_langs": string_array("Language names to exclude, matched case-insensitively."),
                    "include_langs": string_array("When non-empty, count only these languages; Other is available for unrecognized text files."),
                    "no_gitignore": {"type": "boolean", "description": "Do not read .gitignore files while walking directories."},
                    "include_git": {"type": "boolean", "description": "Count .git directories and .git gitfiles instead of skipping them."},
                    "include_submodules": {"type": "boolean", "description": "With vcs=git, include tracked files from initialized submodules."},
                    "vcs": {"type": "string", "enum": ["none", "git", "auto"], "description": "Use tkoc's built-in git index reader; auto falls back to a normal scan when no work tree is found."},
                    "max_file_size": {"type": "number", "minimum": 0, "default": 32, "description": "Largest file to read, in MiB; 0 means no limit."}
                },
                "required": []
            }
        }),
        json!({
            "name": "count_text",
            "title": "Count tokens in text",
            "description": "Count LLM tokens in a UTF-8 text string with tkoc. Returns JSON with bytes and per-tokenizer token counts.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "text": {"type": "string", "description": "UTF-8 text to count."},
                    "tokenizers": string_array("Tokenizer model ids/names, local paths, or http(s) URLs. Defaults to deepseek-v4.1-flash.")
                },
                "required": ["text"]
            }
        }),
        json!({
            "name": "list_tokenizers",
            "title": "List tokenizers",
            "description": "List the tokenizer models in the tkoc site catalog, including which models are defaultChecked. Needs network access on the first call.",
            "inputSchema": {"type": "object", "properties": {}}
        }),
    ]
}

/// Splits comma-separated CLI-style lists and drops empty items.
fn split_values(values: &[String]) -> Vec<String> {
    values
        .iter()
        .flat_map(|raw| raw.split(','))
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

fn normalized_exts(values: &[String]) -> Vec<String> {
    split_values(values)
        .into_iter()
        .map(|value| value.trim_start_matches('.').to_ascii_lowercase())
        .filter(|value| !value.is_empty())
        .collect()
}

fn lower_values(values: &[String]) -> Vec<String> {
    split_values(values)
        .into_iter()
        .map(|value| value.to_ascii_lowercase())
        .collect()
}

fn parse_vcs(value: Option<&str>) -> Result<Vcs, String> {
    match value {
        None => Ok(Vcs::None),
        Some(value) => match value.trim().to_ascii_lowercase().as_str() {
            "" | "none" => Ok(Vcs::None),
            "git" => Ok(Vcs::Git),
            "auto" => Ok(Vcs::Auto),
            other => Err(format!(
                "unsupported vcs {other:?}; expected git, auto, or none"
            )),
        },
    }
}

fn parse_max_file_size(megabytes: Option<f64>) -> Result<Option<u64>, String> {
    match megabytes {
        None => Ok(Some(DEFAULT_MAX_FILE_BYTES)),
        Some(megabytes) => {
            if !megabytes.is_finite() || megabytes < 0.0 {
                return Err("max_file_size must be a non-negative number".to_string());
            }
            if megabytes == 0.0 {
                return Ok(None);
            }
            let bytes = megabytes * MIB as f64;
            if bytes >= u64::MAX as f64 {
                return Ok(Some(u64::MAX));
            }
            Ok(Some((bytes.floor() as u64).max(1)))
        }
    }
}
