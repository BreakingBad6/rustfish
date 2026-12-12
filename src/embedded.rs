use std::path::PathBuf;
#[cfg(all(feature = "embedded-engine", not(test)))]
static ENGINE: &[u8] = include_bytes!(env!("RUSTFISH_EMBEDDED_ENGINE"));
#[cfg(not(all(feature = "embedded-engine", not(test))))]
static ENGINE: &[u8] = &[];
pub fn extract() -> Result<PathBuf, String> {
    if ENGINE.is_empty() {
        return Err("this build has no built-in engine, start it with --engine <path>".to_owned());
    }
    let dir = crate::data_dir();
    let path = dir.join("stockfish.exe");
    let unchanged = std::fs::metadata(&path).is_ok_and(|meta| meta.len() == ENGINE.len() as u64);
    if !unchanged {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        std::fs::write(&path, ENGINE).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(path)
}
