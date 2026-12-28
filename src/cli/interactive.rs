//! `--tokenizer interactive`: ask the user which site tokenizer(s) to use.
//!
//! The prompt goes to stderr and reads one line from stdin, so the actual
//! report on stdout keeps its normal format. An empty answer selects the
//! catalog models marked defaultChecked. wasmer needs `--net` because the
//! catalog and the selected tokenizers are downloaded by this wasm.

use super::remote;
use std::io::{self, Write};

pub const INTERACTIVE: &str = "interactive";

struct Choice {
    provider: String,
    name: String,
    default_checked: bool,
}

fn load_choices() -> Result<Vec<Choice>, String> {
    let url = remote::catalog_url();
    eprintln!("tkoc: fetching tokenizer catalog from {url} ...");
    let catalog = remote::load_catalog()
        .map_err(|error| format!("interactive tokenizer: {error}"))?;
    let mut choices = Vec::new();
    for provider in &catalog.providers {
        for model in &provider.models {
            let name = if model.name.trim().is_empty() {
                model.id.clone()
            } else {
                model.name.clone()
            };
            if name.trim().is_empty() {
                continue;
            }
            choices.push(Choice {
                provider: provider.name.clone(),
                name,
                default_checked: model.default_checked,
            });
        }
    }
    if choices.is_empty() {
        return Err(format!("interactive tokenizer: no tokenizers in catalog {url}"));
    }
    Ok(choices)
}

fn choose(choices: &[Choice]) -> Result<Vec<usize>, String> {
    let mut err = io::stderr().lock();
    writeln!(err, "\nSelect tokenizer(s) from the site:")
        .map_err(|error| format!("interactive tokenizer: {error}"))?;
    let mut provider = "";
    for (index, choice) in choices.iter().enumerate() {
        if choice.provider != provider {
            writeln!(err, "\n  {}:", choice.provider)
                .map_err(|error| format!("interactive tokenizer: {error}"))?;
            provider = &choice.provider;
        }
        let marker = if choice.default_checked { " *" } else { "" };
        writeln!(err, "    {:>2}) {}{}", index + 1, choice.name, marker)
            .map_err(|error| format!("interactive tokenizer: {error}"))?;
    }
    writeln!(
        err,
        "\n  * = default. Enter = defaults; numbers or names can be comma-separated."
    )
    .map_err(|error| format!("interactive tokenizer: {error}"))?;
    write!(err, "  tokenizer> ").map_err(|error| format!("interactive tokenizer: {error}"))?;
    err.flush().map_err(|error| format!("interactive tokenizer: {error}"))?;
    drop(err);

    let mut line = String::new();
    let read = io::stdin()
        .read_line(&mut line)
        .map_err(|error| format!("interactive tokenizer: cannot read stdin: {error}"))?;
    if read == 0 {
        return Err("interactive tokenizer: no selection was read from stdin".to_string());
    }
    let answer = line.trim();
    let mut picks = Vec::new();
    if answer.is_empty() {
        picks.extend(
            choices
                .iter()
                .enumerate()
                .filter(|(_, choice)| choice.default_checked)
                .map(|(index, _)| index)
        );
    } else {
        for token in answer.split([',', ' ', '\t']).filter(|token| !token.is_empty()) {
            if let Ok(number) = token.parse::<usize>() {
                if number == 0 || number > choices.len() {
                    return Err(format!("interactive tokenizer: selection out of range: {token}"));
                }
                picks.push(number - 1);
            } else if let Some(index) = choices
                .iter()
                .position(|choice| choice.name.eq_ignore_ascii_case(token))
            {
                picks.push(index);
            } else {
                return Err(format!("interactive tokenizer: unknown selection: {token}"));
            }
        }
    }
    if picks.is_empty() {
        return Err("interactive tokenizer: no tokenizer selected".to_string());
    }
    let mut unique = Vec::new();
    for index in picks {
        if !unique.contains(&index) {
            unique.push(index);
        }
    }
    Ok(unique)
}

/// Expand every `--tokenizer interactive` entry to the selected model names.
pub fn expand(specs: &[String]) -> Result<Vec<String>, String> {
    if !specs.iter().any(|spec| spec == INTERACTIVE) {
        return Ok(specs.to_vec());
    }
    let choices = load_choices()?;
    let selected = choose(&choices)?;
    let mut expanded = Vec::new();
    for spec in specs {
        if spec == INTERACTIVE {
            for index in &selected {
                expanded.push(choices[*index].name.clone());
            }
        } else {
            expanded.push(spec.clone());
        }
    }
    Ok(expanded)
}
