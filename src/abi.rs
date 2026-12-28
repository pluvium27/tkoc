//! C ABI exported to the browser Worker.
//!
//! Every exported function returns `0` on success and `1` on failure. Both
//! outcomes leave a UTF-8 JSON document in a static output buffer exposed by
//! [`tkoc_out_ptr`] and [`tkoc_out_len`] until the next ABI call. Bad pointers,
//! bad modes, and parse failures become error JSON instead of panics.
//!
//! This module is shared by the browser (`wasm32`) build and native tests. The
//! exported functions are only meaningful on wasm, where `u32` addresses refer
//! to linear memory; native tests call the internal helpers with slices.

use crate::analyze::{self, FileResult};
use crate::lang;
use crate::tokenizer::{self, Tokenizer};
use serde::Serialize;
use std::sync::{Mutex, MutexGuard, OnceLock};

/// Current tokenizer; `None` until a successful `tkoc_init`.
static TOKENIZER: OnceLock<Mutex<Option<Tokenizer>>> = OnceLock::new();
/// JSON output from the most recent ABI call.
static OUTPUT: OnceLock<Mutex<Vec<u8>>> = OnceLock::new();
/// Live allocations returned by `tkoc_alloc`, so bad frees are harmless.
static ALLOCATIONS: OnceLock<Mutex<Vec<Allocation>>> = OnceLock::new();

/// Upper bound for one host allocation. The largest built-in tokenizer is
/// about 33 MiB; anything close to 1 GiB is an invalid request rather than a
/// tokenizer, and refusing it keeps a bad size from aborting the wasm.
const MAX_ALLOCATION_BYTES: usize = 1 << 30;

struct Allocation {
    handle: u32,
    ptr: usize,
    size: usize,
}

fn lock_tokenizer() -> MutexGuard<'static, Option<Tokenizer>> {
    TOKENIZER
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn lock_output() -> MutexGuard<'static, Vec<u8>> {
    OUTPUT
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn lock_allocations() -> MutexGuard<'static, Vec<Allocation>> {
    ALLOCATIONS
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Serializes a success wrapper, falling back to error JSON if that somehow
/// fails. The fallback keeps the return code truthful.
fn success<T: Serialize>(value: &T) -> (i32, String) {
    match serde_json::to_string(value) {
        Ok(json) => (0, json),
        Err(error) => (
            1,
            error_json(&format!("failed to serialize response: {error}")),
        ),
    }
}

#[derive(Serialize)]
struct ErrorResponse<'a> {
    ok: bool,
    error: &'a str,
}

fn error_json(message: &str) -> String {
    serde_json::to_string(&ErrorResponse {
        ok: false,
        error: message,
    })
    .unwrap_or_else(|_| "{\"ok\":false,\"error\":\"failed to serialize error\"}".to_string())
}

#[derive(Serialize)]
struct InitResponse<'a> {
    ok: bool,
    info: InitInfo<'a>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct InitInfo<'a> {
    name: &'a str,
    sha256: &'a str,
    vocab_size: usize,
    merge_count: usize,
    added_tokens: usize,
}

#[derive(Serialize)]
struct CountResponse<'a> {
    ok: bool,
    result: &'a FileResult,
}

#[derive(Serialize)]
struct LanguageResponse<'a> {
    ok: bool,
    language: &'a str,
}

/// Replaces the JSON output buffer.
fn publish(json: &str) {
    let mut output = lock_output();
    output.clear();
    output.extend_from_slice(json.as_bytes());
}

/// Turns a fallible operation into an exit code plus published JSON.
fn finish(result: Result<(i32, String), String>) -> i32 {
    let (code, json) = match result {
        Ok(value) => value,
        Err(error) => (1, error_json(&error)),
    };
    publish(&json);
    code
}

/// Number of bytes in wasm linear memory (0 on native, where the ABI exports
/// are exercised through the internal helpers instead).
#[cfg(target_arch = "wasm32")]
fn linear_memory_size() -> u64 {
    core::arch::wasm32::memory_size(0) as u64 * 65536
}

#[cfg(not(target_arch = "wasm32"))]
fn linear_memory_size() -> u64 {
    0
}

/// Reads `len` bytes at `ptr`, validating that the whole range lies inside
/// linear memory. Zero-length inputs are accepted regardless of `ptr`.
fn read_bytes<'a>(ptr: u32, len: u32) -> Result<&'a [u8], String> {
    if len == 0 {
        return Ok(&[]);
    }
    if ptr == 0 {
        return Err("null pointer for non-empty input".to_string());
    }
    let start = ptr as u64;
    let end = start + len as u64;
    if end > linear_memory_size() {
        return Err(format!("pointer out of bounds (ptr={ptr}, len={len})"));
    }
    // SAFETY: the range was checked against the current linear memory size
    // and `ptr` is non-null. The caller keeps the allocation alive for the
    // duration of the call.
    Ok(unsafe { std::slice::from_raw_parts(ptr as usize as *const u8, len as usize) })
}

fn read_str<'a>(ptr: u32, len: u32) -> Result<&'a str, String> {
    let bytes = read_bytes(ptr, len)?;
    std::str::from_utf8(bytes).map_err(|_| "input is not valid UTF-8".to_string())
}

/// Core of `tkoc_init`: validates the mode, loads the tokenizer, then swaps it
/// into the global slot. A failed load keeps the previous tokenizer.
fn init_impl(name: &str, tokenizer_bytes: &[u8], mode: &str) -> (i32, String) {
    if mode != "all" {
        return (
            1,
            error_json(&format!(
                "unsupported mode {mode:?}; only \"all\" is supported"
            )),
        );
    }
    let loaded = match tokenizer::load(name, tokenizer_bytes) {
        Ok(tokenizer) => tokenizer,
        Err(error) => return (1, error_json(&error)),
    };
    let mut info = loaded.info();
    info.name = name.to_owned();
    {
        let mut guard = lock_tokenizer();
        *guard = Some(loaded);
    }
    success(&InitResponse {
        ok: true,
        info: InitInfo {
            name: &info.name,
            sha256: &info.sha256,
            vocab_size: info.vocab_size,
            merge_count: info.merge_count,
            added_tokens: info.added_tokens,
        },
    })
}

/// Core of `tkoc_count_file` for a caller-supplied counter. Binary files never
/// call `count`.
fn count_response_with<F: FnOnce(&[u8]) -> usize>(
    path: &str,
    data: &[u8],
    count: F,
) -> (i32, String) {
    let result = analyze::analyze_file(path, data, count);
    success(&CountResponse {
        ok: true,
        result: &result,
    })
}

/// Core of `tkoc_count_file` using the current tokenizer.
fn count_impl(path: &str, data: &[u8]) -> (i32, String) {
    let guard = lock_tokenizer();
    match guard.as_ref() {
        Some(tokenizer) => count_response_with(path, data, |bytes| tokenizer.count(bytes)),
        None => (1, error_json("tokenizer is not initialized")),
    }
}

/// Core of `tkoc_language`; needs no tokenizer.
fn language_impl(path: &str, head: &[u8]) -> (i32, String) {
    let language = lang::detect(path, head);
    success(&LanguageResponse { ok: true, language })
}

fn ptr_to_u32(ptr: usize) -> u32 {
    u32::try_from(ptr).unwrap_or(0)
}

/// Allocates `size` bytes for the host to write into and returns a `u32`
/// handle (a linear-memory address on wasm). Returns 0 for size 0 or when the
/// allocation cannot be satisfied.
#[no_mangle]
pub extern "C" fn tkoc_alloc(size: u32) -> u32 {
    let size = size as usize;
    if size == 0 || size > MAX_ALLOCATION_BYTES {
        return 0;
    }
    let mut buffer: Vec<u8> = Vec::new();
    if buffer.try_reserve_exact(size).is_err() {
        return 0;
    }
    buffer.resize(size, 0);
    let boxed: Box<[u8]> = buffer.into_boxed_slice();
    let ptr = Box::into_raw(boxed) as *mut u8 as usize;
    let mut allocations = lock_allocations();
    let handle = allocation_handle(ptr, &allocations);
    allocations.push(Allocation { handle, ptr, size });
    handle
}

/// Chooses the public handle for a new allocation. On wasm the handle is the
/// real linear-memory address; on native it is a synthetic identifier so the
/// exported alloc/free pair remains sound in tests.
fn allocation_handle(ptr: usize, allocations: &[Allocation]) -> u32 {
    #[cfg(not(target_arch = "wasm32"))]
    let _ = ptr;
    #[cfg(target_arch = "wasm32")]
    {
        let _ = allocations;
        ptr_to_u32(ptr)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut candidate: u32 = 1;
        while allocations.iter().any(|item| item.handle == candidate) {
            candidate = candidate.wrapping_add(1);
        }
        candidate
    }
}

/// Frees an allocation from `tkoc_alloc`. Unknown or already-freed handles are
/// ignored. The recorded size is used, so a mismatched `size` argument cannot
/// corrupt the allocator.
#[no_mangle]
pub extern "C" fn tkoc_free(ptr: u32, size: u32) {
    let _ = size;
    if ptr == 0 {
        return;
    }
    let removed = {
        let mut allocations = lock_allocations();
        match allocations.iter().position(|item| item.handle == ptr) {
            Some(index) => Some(allocations.remove(index)),
            None => None,
        }
    };
    if let Some(allocation) = removed {
        deallocate(allocation.ptr, allocation.size);
    }
}

fn deallocate(ptr: usize, size: usize) {
    if ptr == 0 || size == 0 {
        return;
    }
    // SAFETY: `ptr`/`size` came from `Box<[u8]>::into_raw` for exactly this
    // slice length and the entry was removed from the live allocation table.
    unsafe {
        let slice = std::ptr::slice_from_raw_parts_mut(ptr as *mut u8, size);
        drop(Box::from_raw(slice));
    }
}

/// Loads a tokenizer and makes it current. `mode` must be `"all"`.
#[no_mangle]
pub extern "C" fn tkoc_init(
    name_ptr: u32,
    name_len: u32,
    tok_ptr: u32,
    tok_len: u32,
    mode_ptr: u32,
    mode_len: u32,
) -> i32 {
    let result = (|| {
        let name = read_str(name_ptr, name_len)?;
        let tokenizer_bytes = read_bytes(tok_ptr, tok_len)?;
        let mode = read_str(mode_ptr, mode_len)?;
        Ok(init_impl(name, tokenizer_bytes, mode))
    })();
    finish(result)
}

/// Classifies and counts one file with the current tokenizer.
#[no_mangle]
pub extern "C" fn tkoc_count_file(
    path_ptr: u32,
    path_len: u32,
    data_ptr: u32,
    data_len: u32,
) -> i32 {
    let result = (|| {
        let path = read_str(path_ptr, path_len)?;
        let data = read_bytes(data_ptr, data_len)?;
        Ok(count_impl(path, data))
    })();
    finish(result)
}

/// Detects a language from a path plus up to 1024 head bytes; no init needed.
#[no_mangle]
pub extern "C" fn tkoc_language(path_ptr: u32, path_len: u32, head_ptr: u32, head_len: u32) -> i32 {
    let result = (|| {
        let path = read_str(path_ptr, path_len)?;
        let head = read_bytes(head_ptr, head_len)?;
        Ok(language_impl(path, head))
    })();
    finish(result)
}

/// Pointer to the JSON emitted by the most recent ABI call.
#[no_mangle]
pub extern "C" fn tkoc_out_ptr() -> u32 {
    let output = lock_output();
    ptr_to_u32(output.as_ptr() as usize)
}

/// Length in bytes of the JSON emitted by the most recent ABI call.
#[no_mangle]
pub extern "C" fn tkoc_out_len() -> u32 {
    let output = lock_output();
    u32::try_from(output.len()).unwrap_or(u32::MAX)
}

#[cfg(test)]
fn output_text() -> String {
    String::from_utf8_lossy(&lock_output()).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::sync::MutexGuard;

    /// The ABI has process-wide tokenizer state and one output buffer, so the
    /// tests that touch either must not run concurrently.
    static ABI_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn lock_abi() -> MutexGuard<'static, ()> {
        ABI_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn json(code: i32, text: &str) -> Value {
        assert_eq!(code, 0, "expected success JSON: {text}");
        serde_json::from_str(text).expect("valid JSON")
    }

    #[test]
    fn language_impl_reports_detected_language() {
        let (code, text) = language_impl("src/main.go", b"package main\n");
        let value = json(code, &text);
        assert_eq!(value["ok"], true);
        assert_eq!(value["language"], "Go");
        assert_eq!(text, r#"{"ok":true,"language":"Go"}"#);
        let (code, text) = language_impl("solve.m", b"% comment\n");
        assert_eq!(json(code, &text)["language"], "MATLAB");
        let (code, text) = language_impl("unknown.file", b"");
        assert_eq!(json(code, &text)["language"], "Other");
    }

    #[test]
    fn init_rejects_modes_other_than_all() {
        for mode in ["code", "", "split", "ALL"] {
            let (code, text) = init_impl("probe", b"not a tokenizer", mode);
            assert_eq!(code, 1);
            let value: Value = serde_json::from_str(&text).expect("valid JSON");
            assert_eq!(value["ok"], false);
            assert!(value["error"]
                .as_str()
                .is_some_and(|e| e.contains("unsupported mode")));
        }
    }

    #[test]
    fn init_rejects_invalid_tokenizer_data() {
        let (code, text) = init_impl("broken", b"not a tokenizer", "all");
        assert_eq!(code, 1);
        let value: Value = serde_json::from_str(&text).expect("valid JSON");
        assert_eq!(value["ok"], false);
        assert!(value["error"].as_str().is_some_and(|e| !e.is_empty()));
    }

    #[test]
    fn count_before_init_is_an_error() {
        let _guard = lock_abi();
        let (code, text) = count_impl("main.go", b"package main\n");
        assert_eq!(code, 1);
        let value: Value = serde_json::from_str(&text).expect("valid JSON");
        assert_eq!(value["ok"], false);
        assert!(value["error"].as_str().is_some_and(|e| !e.is_empty()));
    }

    #[test]
    fn count_response_shape_for_text_and_binary() {
        let (code, text) =
            count_response_with("src/main.go", b"package main\n", |bytes| bytes.len() + 10);
        assert_eq!(
            text,
            r#"{"ok":true,"result":{"path":"src/main.go","language":"Go","bytes":13,"tokens":23}}"#
        );
        assert_eq!(code, 0);

        let (code, text) = count_response_with("image.bin", b"\x00\x01\x02", |_| {
            panic!("binary files must not be counted")
        });
        assert_eq!(
            text,
            r#"{"ok":true,"result":{"path":"image.bin","language":"","bytes":3,"tokens":0,"binary":true}}"#
        );
        assert_eq!(code, 0);
    }

    #[test]
    fn language_export_uses_empty_inputs_and_publishes_output() {
        let _guard = lock_abi();
        let code = tkoc_language(0, 0, 0, 0);
        assert_eq!(code, 0);
        let text = output_text();
        assert_eq!(text, r#"{"ok":true,"language":"Other"}"#);
        assert_eq!(tkoc_out_len() as usize, text.len());
    }

    #[test]
    fn count_export_with_empty_inputs_needs_init() {
        let _guard = lock_abi();
        let code = tkoc_count_file(0, 0, 0, 0);
        assert_eq!(code, 1);
        let text = output_text();
        let value: Value = serde_json::from_str(&text).expect("valid JSON");
        assert_eq!(value["ok"], false);
    }

    #[test]
    fn out_of_bounds_pointer_is_an_error_not_a_panic() {
        let _guard = lock_abi();
        let code = tkoc_language(1, 4, 0, 0);
        assert_eq!(code, 1);
        let value: Value = serde_json::from_str(&output_text()).expect("valid JSON");
        assert_eq!(value["ok"], false);
        assert!(value["error"]
            .as_str()
            .is_some_and(|e| e.contains("bounds")));

        // A null pointer with a non-empty length is rejected too.
        let code = tkoc_language(0, 4, 0, 0);
        assert_eq!(code, 1);
        let value: Value = serde_json::from_str(&output_text()).expect("valid JSON");
        assert_eq!(value["ok"], false);

        // Length 0 ignores the pointer entirely, so even a bogus address is fine.
        let code = tkoc_language(u32::MAX, 0, u32::MAX, 0);
        assert_eq!(code, 0);
    }

    #[test]
    fn alloc_and_free_round_trip_and_ignore_bad_inputs() {
        assert_eq!(tkoc_alloc(0), 0);
        tkoc_free(0, 0);
        tkoc_free(0xDEAD_BEEF, 16);
        let handle = tkoc_alloc(16);
        assert_ne!(handle, 0);
        tkoc_free(handle, 16);
        tkoc_free(handle, 16); // double free is harmless
        assert_eq!(tkoc_alloc(u32::MAX), 0);
    }

    #[test]
    fn real_tokenizer_init_and_count_round_trip() {
        let _guard = lock_abi();
        {
            let mut guard = lock_tokenizer();
            *guard = None;
        }

        let tokenizer_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("web/public/tokenizers/deepseek-v4.1-flash.json.gz");
        let bytes = std::fs::read(&tokenizer_path).expect("read built-in tokenizer");
        let (code, text) = init_impl("caller-name", &bytes, "all");
        assert_eq!(code, 0, "{text}");
        let value: Value = serde_json::from_str(&text).expect("valid JSON");
        assert_eq!(value["ok"], true);
        assert_eq!(value["info"]["name"], "caller-name");
        assert_eq!(
            value["info"]["sha256"].as_str(),
            Some("c90dfa01249db1be4245780a052ede752e1361c612ac6d08e2bdada7d599476b")
        );
        assert!(value["info"]["vocabSize"].as_u64().is_some_and(|v| v > 0));
        assert!(value["info"]["mergeCount"].as_u64().is_some_and(|v| v > 0));
        assert!(value["info"]["addedTokens"].as_u64().is_some_and(|v| v > 0));

        // Python tokenizers 0.23.3 oracle: 12 tokens for this Go snippet
        // under deepseek-v4.1-flash.
        let go = b"package main\n\nfunc main() { println!(\"hello\") }\n";
        let (code, text) = count_impl("src/main.go", go);
        assert_eq!(code, 0, "{text}");
        let value: Value = serde_json::from_str(&text).expect("valid JSON");
        assert_eq!(value["ok"], true);
        assert_eq!(value["result"]["path"], "src/main.go");
        assert_eq!(value["result"]["language"], "Go");
        assert_eq!(value["result"]["bytes"].as_u64(), Some(go.len() as u64));
        assert_eq!(value["result"]["tokens"].as_u64(), Some(12));
        assert!(value["result"].get("binary").is_none());

        let binary = b"abc\0def";
        let (code, text) = count_impl("blob.bin", binary);
        assert_eq!(code, 0, "{text}");
        let value: Value = serde_json::from_str(&text).expect("valid JSON");
        assert_eq!(value["result"]["binary"], true);
        assert_eq!(value["result"]["language"], "");
        assert_eq!(value["result"]["tokens"].as_u64(), Some(0));

        // A failed re-init must leave the previous tokenizer usable.
        let (code, text) = init_impl("broken", b"not a tokenizer", "all");
        assert_eq!(code, 1, "{text}");
        let (code, text) = count_impl("src/main.go", go);
        assert_eq!(code, 0, "{text}");
        let value: Value = serde_json::from_str(&text).expect("valid JSON");
        assert_eq!(value["result"]["tokens"].as_u64(), Some(12));

        let mut guard = lock_tokenizer();
        *guard = None;
    }
}
