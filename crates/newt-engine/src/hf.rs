//! Pure-Rust TLS Hugging Face Hub client (search, repo GGUF listing, resumable/cancellable pull).

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Deserialize;

use crate::Engine;
use crate::types::{EngineError, HfGgufFile, HfModelSummary, PullProgress};

const HF_API_BASE: &str = "https://huggingface.co/api/models";
const HF_DL_BASE: &str = "https://huggingface.co";

fn http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent(concat!("newt-app/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

fn download_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_body(None)
        .user_agent(concat!("newt-app/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

#[derive(Deserialize)]
struct RawHfModel {
    #[serde(default)]
    id: String,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    likes: u64,
    #[serde(default)]
    pipeline_tag: Option<String>,
    #[serde(default, rename = "lastModified")]
    last_modified: Option<String>,
}

#[derive(Deserialize)]
struct RawHfTreeEntry {
    #[serde(default)]
    path: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    lfs: Option<RawHfLfs>,
}

#[derive(Deserialize)]
struct RawHfLfs {
    #[serde(default)]
    size: u64,
}

fn encode_query_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn extract_quant_label(name: &str) -> String {
    const QUANTS: &[&str] = &[
        "IQ1_S", "IQ1_M", "IQ2_XXS", "IQ2_XS", "IQ2_S", "IQ2_M", "IQ3_XXS", "IQ3_XS", "IQ3_S",
        "IQ3_M", "IQ4_XS", "IQ4_NL", "Q2_K_L", "Q2_K", "Q3_K_XL", "Q3_K_L", "Q3_K_M", "Q3_K_S",
        "Q4_K_XL", "Q4_K_L", "Q4_K_M", "Q4_K_S", "Q4_0", "Q4_1", "Q5_K_XL", "Q5_K_L", "Q5_K_M",
        "Q5_K_S", "Q5_0", "Q5_1", "Q6_K_XL", "Q6_K_L", "Q6_K", "Q8_0", "BF16", "F16", "F32",
        "MXFP4", "TQ1_0", "TQ2_0",
    ];
    let upper = name.to_ascii_uppercase();
    for q in QUANTS {
        if upper.contains(q) {
            return (*q).to_string();
        }
    }
    "GGUF".into()
}

pub fn search_hf_models(query: &str, limit: usize) -> Result<Vec<HfModelSummary>, EngineError> {
    let url = format!(
        "{HF_API_BASE}?search={}&filter=gguf&sort=downloads&direction=-1&limit={}",
        encode_query_component(query.trim()),
        limit.clamp(1, 50)
    );
    let mut req = http_agent().get(&url);
    if let Ok(tok) = std::env::var("HF_TOKEN")
        && !tok.is_empty()
    {
        req = req.header("Authorization", &format!("Bearer {tok}"));
    }
    let mut resp = req
        .call()
        .map_err(|e| EngineError::Network(format!("Hugging Face search failed: {e}")))?;
    let rows: Vec<RawHfModel> = resp
        .body_mut()
        .read_json()
        .map_err(|e| EngineError::Network(format!("invalid HF response: {e}")))?;
    Ok(rows
        .into_iter()
        .filter(|r| !r.id.is_empty())
        .map(|r| HfModelSummary {
            repo_id: r.id,
            downloads: r.downloads,
            likes: r.likes,
            pipeline_tag: r.pipeline_tag.unwrap_or_default(),
            last_modified: r.last_modified.unwrap_or_default(),
        })
        .collect())
}

pub fn list_hf_ggufs(repo_id: &str, engine: &dyn Engine) -> Result<Vec<HfGgufFile>, EngineError> {
    let clean = repo_id.trim().trim_matches('/');
    let url = format!("{HF_API_BASE}/{clean}/tree/main?recursive=true");
    let mut req = http_agent().get(&url);
    if let Ok(tok) = std::env::var("HF_TOKEN")
        && !tok.is_empty()
    {
        req = req.header("Authorization", &format!("Bearer {tok}"));
    }
    let mut resp = req
        .call()
        .map_err(|e| EngineError::Network(format!("Failed to list {clean}: {e}")))?;
    let entries: Vec<RawHfTreeEntry> = resp
        .body_mut()
        .read_json()
        .map_err(|e| EngineError::Network(format!("invalid HF tree JSON: {e}")))?;

    let mut out = Vec::new();
    for e in entries {
        if !e.path.to_ascii_lowercase().ends_with(".gguf") {
            continue;
        }
        let size_bytes = e
            .lfs
            .as_ref()
            .map(|l| l.size)
            .filter(|&s| s > 0)
            .unwrap_or(e.size);
        let is_mmproj = e.path.to_ascii_lowercase().contains("mmproj");
        let fit = engine
            .estimate_fit_from_size(size_bytes, 4096)
            .unwrap_or_default();
        out.push(HfGgufFile {
            repo_id: clean.to_string(),
            quant_label: extract_quant_label(&e.path),
            filename: e.path,
            size_bytes,
            shard_count: 1,
            is_mmproj,
            fit,
        });
    }
    out.sort_by_key(|f| (f.is_mmproj, f.size_bytes));
    Ok(out)
}

pub fn pull_hf_file(
    repo_id: &str,
    filename: &str,
    dest_dir: &Path,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(PullProgress),
) -> Result<PathBuf, EngineError> {
    fs::create_dir_all(dest_dir)?;
    let leaf = Path::new(filename)
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| EngineError::InvalidArg(format!("invalid filename: {filename}")))?;
    let final_path = dest_dir.join(leaf);
    let part_path = dest_dir.join(format!("{leaf}.part"));

    let url = format!("{HF_DL_BASE}/{repo_id}/resolve/main/{filename}");
    let mut req = download_agent().get(&url);
    if let Ok(tok) = std::env::var("HF_TOKEN")
        && !tok.is_empty()
    {
        req = req.header("Authorization", &format!("Bearer {tok}"));
    }

    let resp = req
        .call()
        .map_err(|e| EngineError::Network(format!("download failed for {filename}: {e}")))?;

    let total_bytes = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);

    let mut reader = resp.into_body().into_reader();
    let mut file = File::create(&part_path)?;
    let mut buf = vec![0u8; 256 * 1024];
    let mut downloaded: u64 = 0;

    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = fs::remove_file(&part_path);
            return Err(EngineError::Failed("download cancelled".into()));
        }
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])?;
        downloaded += n as u64;
        on_progress(PullProgress {
            repo_id: repo_id.to_string(),
            filename: filename.to_string(),
            bytes_downloaded: downloaded,
            total_bytes,
            status: "downloading".into(),
        });
    }
    file.flush()?;
    drop(file);
    fs::rename(&part_path, &final_path)?;
    on_progress(PullProgress {
        repo_id: repo_id.to_string(),
        filename: filename.to_string(),
        bytes_downloaded: downloaded,
        total_bytes: total_bytes.max(downloaded),
        status: "complete".into(),
    });
    Ok(final_path)
}
