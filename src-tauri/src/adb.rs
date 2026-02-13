use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use reqwest::blocking::Response;
use zip::write::FileOptions;

use crate::models::{AdbInfo, Device, DownloadResult, ExtractedFile, ExtractResult, InstallResult};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

fn resolve_adb_path(raw: &str) -> PathBuf {
    let path = PathBuf::from(raw);
    if path.is_dir() {
        let exe = if cfg!(windows) { "adb.exe" } else { "adb" };
        return path.join(exe);
    }
    path
}

fn run_adb<I, S>(adb_path: &Path, args: I) -> Result<std::process::Output, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut cmd = Command::new(adb_path);
    cmd.args(args);
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.output().map_err(|e| format!("Failed to run adb: {e}"))
}

fn output_to_string(output: &std::process::Output) -> String {
    let mut combined = String::new();
    if !output.stdout.is_empty() {
        combined.push_str(String::from_utf8_lossy(&output.stdout).trim());
    }
    if !output.stderr.is_empty() {
        if !combined.is_empty() {
            combined.push_str("\n");
        }
        combined.push_str(String::from_utf8_lossy(&output.stderr).trim());
    }
    combined
}

pub fn adb_info(adb_path_raw: &str, serial: Option<&str>) -> Result<AdbInfo, String> {
    let adb_path = resolve_adb_path(adb_path_raw);
    let output = run_adb(&adb_path, ["version"])?;
    if !output.status.success() {
        return Err(output_to_string(&output));
    }
    let version = String::from_utf8_lossy(&output.stdout)
        .lines()
        .next()
        .unwrap_or("")
        .to_string();

    let supports_exec_out = if let Some(serial) = serial {
        let probe = run_adb(&adb_path, ["-s", serial, "exec-out", "echo", "__adb_probe__"]);
        match probe {
            Ok(p) if p.status.success() => {
                String::from_utf8_lossy(&p.stdout).contains("__adb_probe__")
            }
            _ => false,
        }
    } else {
        false
    };

    Ok(AdbInfo {
        version,
        supports_exec_out,
    })
}

pub fn list_devices(adb_path_raw: &str) -> Result<Vec<Device>, String> {
    let adb_path = resolve_adb_path(adb_path_raw);
    let output = run_adb(&adb_path, ["devices", "-l"])?;
    if !output.status.success() {
        return Err(output_to_string(&output));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut devices = Vec::new();
    for line in stdout.lines() {
        if line.starts_with("List of devices") || line.trim().is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let serial = match parts.next() {
            Some(s) => s.to_string(),
            None => continue,
        };
        let state = parts.next().unwrap_or("").to_string();
        let description = parts.collect::<Vec<_>>().join(" ");
        devices.push(Device {
            serial,
            state,
            description,
        });
    }
    Ok(devices)
}

pub fn list_packages(adb_path_raw: &str, serial: &str) -> Result<Vec<String>, String> {
    let adb_path = resolve_adb_path(adb_path_raw);
    let output = run_adb(&adb_path, ["-s", serial, "shell", "pm", "list", "packages", "-3"])?;
    if !output.status.success() {
        return Err(output_to_string(&output));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let packages = stdout
        .lines()
        .filter_map(|line| line.strip_prefix("package:"))
        .map(|s| s.trim().to_string())
        .collect::<Vec<_>>();
    Ok(packages)
}

pub fn apk_paths(adb_path_raw: &str, serial: &str, package: &str) -> Result<Vec<String>, String> {
    let adb_path = resolve_adb_path(adb_path_raw);
    let output = run_adb(&adb_path, ["-s", serial, "shell", "pm", "path", package])?;
    if !output.status.success() {
        return Err(output_to_string(&output));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let paths = stdout
        .lines()
        .filter_map(|line| line.strip_prefix("package:"))
        .map(|s| s.trim().to_string())
        .collect::<Vec<_>>();
    Ok(paths)
}

fn pull_file(adb_path: &Path, serial: &str, remote: &str, dest: &Path) -> Result<(), String> {
    let output = run_adb(adb_path, ["-s", serial, "pull", remote, dest.to_string_lossy().as_ref()])?;
    if !output.status.success() {
        return Err(output_to_string(&output));
    }
    Ok(())
}

fn stream_file(adb_path: &Path, args: &[&str], dest: &Path) -> Result<(), String> {
    let mut cmd = Command::new(adb_path);
    cmd.args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| format!("Failed to spawn adb: {e}"))?;

    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Missing adb stdout".to_string())?;
    let mut file = File::create(dest).map_err(|e| format!("Failed to create file: {e}"))?;
    std::io::copy(&mut stdout, &mut file)
        .map_err(|e| format!("Failed to write file: {e}"))?;

    let mut stderr = String::new();
    if let Some(mut err) = child.stderr.take() {
        let _ = err.read_to_string(&mut stderr);
    }

    let status = child
        .wait()
        .map_err(|e| format!("Failed to wait for adb: {e}"))?;
    if !status.success() {
        let msg = if stderr.trim().is_empty() {
            "adb exec-out failed".to_string()
        } else {
            stderr
        };
        return Err(msg);
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtractMethod {
    Auto,
    Pull,
    ExecOut,
    ShellCat,
}

pub fn extract_apks(
    adb_path_raw: &str,
    serial: &str,
    package: &str,
    output_dir: &Path,
    method: ExtractMethod,
) -> Result<ExtractResult, String> {
    let adb_path = resolve_adb_path(adb_path_raw);
    let paths = apk_paths(adb_path_raw, serial, package)?;
    if paths.is_empty() {
        return Err("No APK paths found".to_string());
    }

    let package_dir = output_dir.join(package);
    fs::create_dir_all(&package_dir).map_err(|e| format!("Failed to create output dir: {e}"))?;

    let mut files = Vec::new();
    let is_split = paths.len() > 1;
    for remote in paths {
        let file_name = Path::new(&remote)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("base.apk");
        let local_name = if !is_split {
            format!("{package}.apk")
        } else if file_name == "base.apk" {
            format!("{package}.apk")
        } else {
            file_name.to_string()
        };
        let local_path = package_dir.join(local_name);

        let used = if method == ExtractMethod::Auto {
            match pull_file(&adb_path, serial, &remote, &local_path) {
                Ok(_) => "pull".to_string(),
                Err(_) => match stream_file(
                    &adb_path,
                    &["-s", serial, "exec-out", "cat", &remote],
                    &local_path,
                ) {
                    Ok(_) => "exec-out".to_string(),
                    Err(_) => {
                        stream_file(
                            &adb_path,
                            &["-s", serial, "shell", "cat", &remote],
                            &local_path,
                        )
                        .map_err(|e| format!("All extract methods failed: {e}"))?;
                        "shell-cat".to_string()
                    }
                },
            }
        } else if method == ExtractMethod::Pull {
            pull_file(&adb_path, serial, &remote, &local_path)?;
            "pull".to_string()
        } else if method == ExtractMethod::ExecOut {
            stream_file(&adb_path, &["-s", serial, "exec-out", "cat", &remote], &local_path)?;
            "exec-out".to_string()
        } else {
            stream_file(&adb_path, &["-s", serial, "shell", "cat", &remote], &local_path)?;
            "shell-cat".to_string()
        };

        files.push(ExtractedFile {
            remote_path: remote,
            local_path: local_path.to_string_lossy().to_string(),
            method: used,
        });
    }

    Ok(ExtractResult {
        package: package.to_string(),
        is_split,
        output_dir: package_dir.to_string_lossy().to_string(),
        files,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallMethod {
    Auto,
    AdbInstall,
    PushPm,
}

pub fn install_apks(
    adb_path_raw: &str,
    serial: &str,
    files: &[String],
    replace: bool,
    method: InstallMethod,
) -> Result<InstallResult, String> {
    let adb_path = resolve_adb_path(adb_path_raw);
    if files.is_empty() {
        return Err("No APK files selected".to_string());
    }

    let direct = || -> Result<(), String> {
        if files.len() == 1 {
            let mut args = vec!["-s", serial, "install"];
            if replace {
                args.push("-r");
            }
            args.push(files[0].as_str());
            let output = run_adb(&adb_path, args)?;
            if !output.status.success() {
                return Err(output_to_string(&output));
            }
        } else {
            let mut args = vec!["-s", serial, "install-multiple"];
            if replace {
                args.push("-r");
            }
            for f in files {
                args.push(f.as_str());
            }
            let output = run_adb(&adb_path, args)?;
            if !output.status.success() {
                return Err(output_to_string(&output));
            }
        }
        Ok(())
    };

    let push_pm = || -> Result<(), String> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| format!("Time error: {e}"))?
            .as_secs();
        let remote_dir = format!("/data/local/tmp/aab-extract-{now}");
        let mkdir = run_adb(&adb_path, ["-s", serial, "shell", "mkdir", "-p", &remote_dir])?;
        if !mkdir.status.success() {
            return Err(output_to_string(&mkdir));
        }

        let mut remote_files = Vec::new();
        for file in files {
            let name = Path::new(file)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("base.apk");
            let remote_path = format!("{remote_dir}/{name}");
            let push = run_adb(&adb_path, ["-s", serial, "push", file.as_str(), &remote_path])?;
            if !push.status.success() {
                let _ = run_adb(&adb_path, ["-s", serial, "shell", "rm", "-rf", &remote_dir]);
                return Err(output_to_string(&push));
            }
            remote_files.push(remote_path);
        }

        let result = if remote_files.len() == 1 {
            let mut args = vec!["-s", serial, "shell", "pm", "install"];
            if replace {
                args.push("-r");
            }
            args.push(remote_files[0].as_str());
            run_adb(&adb_path, args)
        } else {
            let mut args = vec!["-s", serial, "shell", "pm", "install-multiple"];
            if replace {
                args.push("-r");
            }
            for f in &remote_files {
                args.push(f.as_str());
            }
            run_adb(&adb_path, args)
        };

        let _ = run_adb(&adb_path, ["-s", serial, "shell", "rm", "-rf", &remote_dir]);

        let output = result?;
        if !output.status.success() {
            return Err(output_to_string(&output));
        }
        Ok(())
    };

    if method == InstallMethod::AdbInstall {
        direct()?;
        return Ok(InstallResult {
            installed: true,
            method: "adb-install".to_string(),
        });
    }

    if method == InstallMethod::PushPm {
        push_pm()?;
        return Ok(InstallResult {
            installed: true,
            method: "push-pm".to_string(),
        });
    }

    match direct() {
        Ok(()) => Ok(InstallResult {
            installed: true,
            method: "adb-install".to_string(),
        }),
        Err(_) => {
            push_pm()?;
            Ok(InstallResult {
                installed: true,
                method: "push-pm".to_string(),
            })
        }
    }
}

pub fn is_package_installed(
    adb_path_raw: &str,
    serial: &str,
    package: &str,
) -> Result<bool, String> {
    let adb_path = resolve_adb_path(adb_path_raw);
    let output = run_adb(&adb_path, ["-s", serial, "shell", "pm", "path", package])?;
    if !output.status.success() {
        return Err(output_to_string(&output));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(stdout.lines().any(|line| line.starts_with("package:")))
}

pub fn bundle_apks(package: &str, files: &[String], output_dir: &Path) -> Result<String, String> {
    if files.is_empty() {
        return Err("No APK files to bundle".to_string());
    }
    fs::create_dir_all(output_dir).map_err(|e| format!("Failed to create output dir: {e}"))?;
    let bundle_path = output_dir.join(format!("{package}.apks"));
    let file = File::create(&bundle_path).map_err(|e| format!("Failed to create bundle: {e}"))?;
    let mut zip = zip::ZipWriter::new(file);
    let options = FileOptions::default();

    for path in files {
        let name = Path::new(path)
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| format!("Invalid filename for {path}"))?;
        zip.start_file(name, options)
            .map_err(|e| format!("Zip error: {e}"))?;
        let mut src = File::open(path).map_err(|e| format!("Failed to open {path}: {e}"))?;
        std::io::copy(&mut src, &mut zip).map_err(|e| format!("Zip write error: {e}"))?;
    }

    zip.finish()
        .map_err(|e| format!("Failed to finalize bundle: {e}"))?;
    Ok(bundle_path.to_string_lossy().to_string())
}

fn platform_tools_url() -> Result<&'static str, String> {
    match std::env::consts::OS {
        "windows" => Ok("https://dl.google.com/android/repository/platform-tools-latest-windows.zip"),
        "macos" => Ok("https://dl.google.com/android/repository/platform-tools-latest-darwin.zip"),
        "linux" => Ok("https://dl.google.com/android/repository/platform-tools-latest-linux.zip"),
        other => Err(format!("Unsupported OS: {other}")),
    }
}

fn download_to_file(mut resp: Response, dest: &Path) -> Result<(), String> {
    if !resp.status().is_success() {
        return Err(format!("Download failed: HTTP {}", resp.status()));
    }
    let mut out = File::create(dest).map_err(|e| format!("Failed to create file: {e}"))?;
    std::io::copy(&mut resp, &mut out).map_err(|e| format!("Failed to write file: {e}"))?;
    Ok(())
}

fn extract_zip(zip_path: &Path, dest_dir: &Path) -> Result<(), String> {
    let file = File::open(zip_path).map_err(|e| format!("Failed to open zip: {e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("Invalid zip: {e}"))?;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| format!("Zip error: {e}"))?;
        let outpath = match entry.enclosed_name() {
            Some(path) => dest_dir.join(path),
            None => continue,
        };

        if entry.name().ends_with('/') {
            fs::create_dir_all(&outpath)
                .map_err(|e| format!("Failed to create dir: {e}"))?;
        } else {
            if let Some(parent) = outpath.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create dir: {e}"))?;
            }
            let mut outfile = File::create(&outpath)
                .map_err(|e| format!("Failed to create file: {e}"))?;
            std::io::copy(&mut entry, &mut outfile)
                .map_err(|e| format!("Failed to extract file: {e}"))?;

            #[cfg(unix)]
            if let Some(mode) = entry.unix_mode() {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&outpath, fs::Permissions::from_mode(mode))
                    .map_err(|e| format!("Failed to set permissions: {e}"))?;
            }
        }
    }

    Ok(())
}

pub fn download_platform_tools(dest_dir: &Path) -> Result<DownloadResult, String> {
    fs::create_dir_all(dest_dir).map_err(|e| format!("Failed to create dir: {e}"))?;
    let url = platform_tools_url()?;
    let zip_path = dest_dir.join("platform-tools.zip");

    let resp = reqwest::blocking::get(url)
        .map_err(|e| format!("Download failed: {e}"))?;
    download_to_file(resp, &zip_path)?;
    extract_zip(&zip_path, dest_dir)?;
    let _ = fs::remove_file(&zip_path);

    let tools_dir = dest_dir.join("platform-tools");
    let adb_name = if cfg!(windows) { "adb.exe" } else { "adb" };
    let adb_path = tools_dir.join(adb_name);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if adb_path.exists() {
            let _ = fs::set_permissions(&adb_path, fs::Permissions::from_mode(0o755));
        }
    }

    Ok(DownloadResult {
        platform_tools_dir: tools_dir.to_string_lossy().to_string(),
        adb_path: adb_path.to_string_lossy().to_string(),
    })
}
