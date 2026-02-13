use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Settings {
    pub adb_path: Option<String>,
    pub platform_tools_dir: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Device {
    pub serial: String,
    pub state: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ApkPath {
    pub path: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExtractedFile {
    pub remote_path: String,
    pub local_path: String,
    pub method: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExtractResult {
    pub package: String,
    pub is_split: bool,
    pub output_dir: String,
    pub files: Vec<ExtractedFile>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstallResult {
    pub installed: bool,
    pub method: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdbInfo {
    pub version: String,
    pub supports_exec_out: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct DownloadResult {
    pub platform_tools_dir: String,
    pub adb_path: String,
}
