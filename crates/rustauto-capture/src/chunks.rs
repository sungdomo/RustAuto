use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::rsp::MAX_CAPTURE_BYTES_CEILING;

/// Collect chunk files from explicit file paths and/or directories (sorting directory
/// entries in lexical order).
pub fn collect_chunk_files(inputs: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    for p in inputs {
        if p.is_dir() {
            let mut dir_entries: Vec<PathBuf> = fs::read_dir(p)
                .map_err(|e| format!("failed to read chunk dir {}: {e}", p.display()))?
                .filter_map(|e| e.ok().map(|de| de.path()))
                .filter(|path| path.is_file())
                .collect();
            dir_entries.sort();
            files.extend(dir_entries);
        } else {
            files.push(p.clone());
        }
    }
    if files.is_empty() {
        return Err("no chunk files found to reassemble".to_string());
    }
    Ok(files)
}

/// Read and concatenate streamed chunk files (from explicit file paths or directories
/// in lexical order) into a single byte vector, enforcing `MAX_CAPTURE_BYTES_CEILING`.
pub fn read_reassembled_chunks(inputs: &[PathBuf]) -> Result<Vec<u8>, String> {
    let files = collect_chunk_files(inputs)?;
    let max_bytes = MAX_CAPTURE_BYTES_CEILING as u64;
    let mut total_bytes: u64 = 0;
    let mut combined = Vec::new();
    for f in &files {
        let meta =
            fs::metadata(f).map_err(|e| format!("failed to stat chunk {}: {e}", f.display()))?;
        let chunk_len = meta.len();
        total_bytes = total_bytes.checked_add(chunk_len).ok_or_else(|| {
            format!(
                "cumulative chunk size overflows u64 at {} (limit {max_bytes} bytes)",
                f.display()
            )
        })?;
        if total_bytes > max_bytes {
            return Err(format!(
                "cumulative chunk size {total_bytes} bytes exceeds limit ({max_bytes} bytes) at {}",
                f.display()
            ));
        }
        let file =
            fs::File::open(f).map_err(|e| format!("failed to open chunk {}: {e}", f.display()))?;
        let remaining = max_bytes - (combined.len() as u64);
        let mut buf = Vec::new();
        file.take(remaining + 1)
            .read_to_end(&mut buf)
            .map_err(|e| format!("failed to read chunk {}: {e}", f.display()))?;
        if buf.len() as u64 > remaining {
            return Err(format!(
                "chunk {} grew past cumulative limit ({max_bytes} bytes) during read",
                f.display()
            ));
        }
        combined.extend_from_slice(&buf);
    }
    Ok(combined)
}

/// Reassemble streamed chunk files, validate the combined payload with `validate`,
/// and optionally write the validated payload to `out_path`.
pub fn reassemble_chunks_with_validator<F>(
    inputs: &[PathBuf],
    out_path: Option<&Path>,
    validate: F,
) -> Result<Vec<u8>, String>
where
    F: FnOnce(&[u8]) -> Result<(), String>,
{
    let combined = read_reassembled_chunks(inputs)?;
    validate(&combined)?;
    if let Some(out) = out_path {
        if let Some(parent) = out.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
        }
        fs::write(out, &combined).map_err(|e| format!("failed to write {}: {e}", out.display()))?;
    }
    Ok(combined)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustauto_targets::temp_fs::PrivateTempDir;

    #[test]
    fn read_reassembled_chunks_rejects_cumulative_size_above_ceiling() {
        let dir = PrivateTempDir::new("rustauto-chunk-limit").unwrap();
        let big = dir.path().join("oversized.bin");
        let f = fs::File::create(&big).unwrap();
        f.set_len((MAX_CAPTURE_BYTES_CEILING as u64) + 1).unwrap();
        drop(f);

        let err = read_reassembled_chunks(&[big]).unwrap_err();
        assert!(err.contains("exceeds limit"), "{err}");
    }
}
