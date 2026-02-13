import { useEffect, useMemo, useState, type CSSProperties } from "react";
import { message, open } from "@tauri-apps/api/dialog";
import { invoke } from "@tauri-apps/api/tauri";

type Settings = {
  adb_path?: string | null;
  platform_tools_dir?: string | null;
};

type Device = {
  serial: string;
  state: string;
  description: string;
};

type ExtractedFile = {
  remote_path: string;
  local_path: string;
  method: string;
};

type ExtractResult = {
  package: string;
  is_split: boolean;
  output_dir: string;
  files: ExtractedFile[];
};

type AdbInfo = {
  version: string;
  supports_exec_out: boolean;
};

type InstallResult = {
  installed: boolean;
  method: string;
};

type DownloadResult = {
  platform_tools_dir: string;
  adb_path: string;
};

type Notice = { kind: "info" | "error" | "success"; message: string } | null;

const extractMethods = [
  { value: "auto", label: "Auto (pull → exec-out → shell)" },
  { value: "pull", label: "adb pull" },
  { value: "exec-out", label: "adb exec-out cat" },
  { value: "shell-cat", label: "adb shell cat" },
];

const installMethods = [
  { value: "auto", label: "Auto (adb install → push+pm)" },
  { value: "adb-install", label: "adb install / install-multiple" },
  { value: "push-pm", label: "adb push + pm install" },
];

export default function App() {
  const [adbPath, setAdbPath] = useState("");
  const [toolsDir, setToolsDir] = useState("");
  const [adbInfo, setAdbInfo] = useState<AdbInfo | null>(null);
  const [devices, setDevices] = useState<Device[]>([]);
  const [selectedDevice, setSelectedDevice] = useState("");
  const [packages, setPackages] = useState<string[]>([]);
  const [packageFilter, setPackageFilter] = useState("");
  const [selectedPackage, setSelectedPackage] = useState("");
  const [apkPaths, setApkPaths] = useState<string[]>([]);
  const [outputDir, setOutputDir] = useState("");
  const [extractMethod, setExtractMethod] = useState("auto");
  const [extractResult, setExtractResult] = useState<ExtractResult | null>(null);
  const [bundlePath, setBundlePath] = useState("");
  const [installFiles, setInstallFiles] = useState<string[]>([]);
  const [installMethod, setInstallMethod] = useState("auto");
  const [replaceExisting, setReplaceExisting] = useState(true);
  const [verifyPackage, setVerifyPackage] = useState("");
  const [installVerified, setInstallVerified] = useState(false);
  const [notice, setNotice] = useState<Notice>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [logs, setLogs] = useState<string[]>([]);
  const [setupConfirmed, setSetupConfirmed] = useState(false);
  const [showSetupPage, setShowSetupPage] = useState(true);

  const adbReady = adbPath.trim().length > 0;
  const canProceed = adbReady && setupConfirmed;

  const busyMessage = useMemo(() => {
    if (busy === "devices") return "디바이스 목록을 불러오는 중입니다.";
    if (busy === "packages") return "패키지명 목록을 불러오는 중입니다.";
    if (busy === "paths") return "APK 경로를 불러오는 중입니다.";
    if (busy === "extract") return "APK를 추출하는 중입니다.";
    if (busy === "install") return "APK를 설치하는 중입니다.";
    if (busy === "adb") return "ADB 상태를 확인하는 중입니다.";
    if (busy === "download") return "platform-tools를 다운로드하는 중입니다.";
    return "";
  }, [busy]);

  const filteredPackages = useMemo(() => {
    if (!packageFilter.trim()) {
      return packages;
    }
    const q = packageFilter.toLowerCase();
    return packages.filter((pkg) => pkg.toLowerCase().includes(q));
  }, [packages, packageFilter]);

  const log = (message: string) => {
    const time = new Date().toLocaleTimeString();
    setLogs((prev) => [`[${time}] ${message}`, ...prev].slice(0, 200));
  };

  const setStatus = (kind: "info" | "error" | "success", message: string) => {
    setNotice({ kind, message });
    log(message);
  };

  useEffect(() => {
    invoke<Settings>("get_settings")
      .then((settings) => {
        setAdbPath(settings.adb_path ?? "");
        setToolsDir(settings.platform_tools_dir ?? "");
      })
      .catch((err) => setStatus("error", `Failed to load settings: ${err}`));
  }, []);

  useEffect(() => {
    if (!verifyPackage.trim() && selectedPackage) {
      setVerifyPackage(selectedPackage);
    }
  }, [selectedPackage, verifyPackage]);

  useEffect(() => {
    setInstallVerified(false);
  }, [selectedDevice, installFiles.join(";"), verifyPackage]);

  const saveSettings = async () => {
    const settings: Settings = {
      adb_path: adbPath.trim() ? adbPath.trim() : null,
      platform_tools_dir: toolsDir.trim() ? toolsDir.trim() : null,
    };
    await invoke<Settings>("save_settings", { settings });
    setStatus("success", "Settings saved.");
  };

  const browseAdb = async () => {
    const selection = await open({
      multiple: false,
      directory: false,
    });
    if (selection && typeof selection === "string") {
      setAdbPath(selection);
    }
  };

  const browseToolsDir = async () => {
    const selection = await open({ multiple: false, directory: true });
    if (selection && typeof selection === "string") {
      setToolsDir(selection);
    }
  };

  const validateAdb = async () => {
    if (!adbPath.trim()) {
      setStatus("error", "ADB 경로를 먼저 지정해 주세요.");
      return;
    }
    setBusy("adb");
    try {
      const info = await invoke<AdbInfo>("validate_adb", {
        adbPath,
        serial: selectedDevice || null,
      });
      setAdbInfo(info);
      setStatus("success", `ADB OK: ${info.version}`);
    } catch (err) {
      setStatus("error", `ADB 확인 실패: ${err}`);
    } finally {
      setBusy(null);
    }
  };

  const downloadTools = async () => {
    if (!toolsDir.trim()) {
      setStatus("error", "다운로드 위치를 선택해 주세요.");
      return;
    }
    setBusy("download");
    try {
      const result = await invoke<DownloadResult>("download_platform_tools", {
        destDir: toolsDir,
      });
      setToolsDir(result.platform_tools_dir);
      setAdbPath(result.adb_path);
      await invoke<Settings>("save_settings", {
        settings: {
          adb_path: result.adb_path,
          platform_tools_dir: result.platform_tools_dir,
        },
      });
      setStatus("success", "platform-tools 다운로드 완료.");
    } catch (err) {
      setStatus("error", `다운로드 실패: ${err}`);
    } finally {
      setBusy(null);
    }
  };

  const refreshDevices = async () => {
    if (!canProceed) {
      setStatus("error", "필수 설정을 완료한 뒤 진행해 주세요.");
      return;
    }
    if (!adbPath.trim()) {
      setStatus("error", "ADB 경로를 먼저 지정해 주세요.");
      return;
    }
    setBusy("devices");
    try {
      const list = await invoke<Device[]>("list_devices", { adbPath });
      setDevices(list);
      if (!list.find((d) => d.serial === selectedDevice)) {
        setSelectedDevice("");
      }
      setStatus("success", `디바이스 ${list.length}대 감지.`);
    } catch (err) {
      setStatus("error", `디바이스 조회 실패: ${err}`);
    } finally {
      setBusy(null);
    }
  };

  const loadPackages = async (serial: string) => {
    if (!canProceed) {
      setStatus("error", "필수 설정을 완료한 뒤 진행해 주세요.");
      return;
    }
    if (!serial) {
      return;
    }
    setBusy("packages");
    try {
      const list = await invoke<string[]>("list_packages", { adbPath, serial });
      setPackages(list);
      setSelectedPackage("");
      setApkPaths([]);
      setStatus("success", `앱 ${list.length}개 조회.`);
      const info = await invoke<AdbInfo>("validate_adb", {
        adbPath,
        serial,
      });
      setAdbInfo(info);
    } catch (err) {
      setStatus("error", `패키지 조회 실패: ${err}`);
    } finally {
      setBusy(null);
    }
  };

  const fetchApkPaths = async () => {
    if (!canProceed) {
      setStatus("error", "필수 설정을 완료한 뒤 진행해 주세요.");
      return;
    }
    if (!selectedDevice || !selectedPackage) {
      setStatus("error", "디바이스와 패키지를 선택해 주세요.");
      return;
    }
    setBusy("paths");
    try {
      const paths = await invoke<string[]>("get_apk_paths", {
        adbPath,
        serial: selectedDevice,
        package: selectedPackage,
      });
      setApkPaths(paths);
      setStatus("success", `APK 경로 ${paths.length}개 확인.`);
    } catch (err) {
      setStatus("error", `APK 경로 조회 실패: ${err}`);
    } finally {
      setBusy(null);
    }
  };

  const browseOutputDir = async () => {
    const selection = await open({ multiple: false, directory: true });
    if (selection && typeof selection === "string") {
      setOutputDir(selection);
    }
  };

  const extractApks = async () => {
    if (!canProceed) {
      setStatus("error", "필수 설정을 완료한 뒤 진행해 주세요.");
      return;
    }
    if (!selectedDevice || !selectedPackage) {
      setStatus("error", "디바이스와 패키지를 선택해 주세요.");
      return;
    }
    if (!outputDir.trim()) {
      setStatus("error", "저장 폴더를 선택해 주세요.");
      return;
    }
    setBusy("extract");
    try {
      const result = await invoke<ExtractResult>("extract_apks", {
        adbPath,
        serial: selectedDevice,
        package: selectedPackage,
        outputDir,
        method: extractMethod,
      });
      setExtractResult(result);
      setBundlePath("");
      setInstallFiles(result.files.map((f) => f.local_path));
      setStatus(
        "success",
        result.is_split
          ? "Split APK 추출 완료 (base + splits)."
          : "단일 APK 추출 완료."
      );
    } catch (err) {
      setStatus("error", `추출 실패: ${err}`);
    } finally {
      setBusy(null);
    }
  };

  const browseInstallFiles = async () => {
    const selection = await open({
      multiple: true,
      directory: false,
      filters: [{ name: "APK", extensions: ["apk"] }],
    });
    if (!selection) {
      return;
    }
    if (Array.isArray(selection)) {
      setInstallFiles(selection);
    } else {
      setInstallFiles([selection]);
    }
  };

  const installApks = async () => {
    if (!canProceed) {
      setStatus("error", "필수 설정을 완료한 뒤 진행해 주세요.");
      return;
    }
    if (!selectedDevice) {
      setStatus("error", "디바이스를 선택해 주세요.");
      return;
    }
    if (!installFiles.length) {
      setStatus("error", "설치할 APK를 선택해 주세요.");
      return;
    }
    if (!verifyPackage.trim()) {
      setStatus("error", "설치 확인용 패키지명을 입력해 주세요.");
      return;
    }
    setBusy("install");
    try {
      const result = await invoke<InstallResult>("install_apks", {
        adbPath,
        serial: selectedDevice,
        files: installFiles,
        replace: replaceExisting,
        method: installMethod,
      });
      const installed = await invoke<boolean>("is_package_installed", {
        adbPath,
        serial: selectedDevice,
        package: verifyPackage.trim(),
      });
      if (!installed) {
        setStatus("error", "설치 확인 실패: 패키지를 찾을 수 없습니다.");
        return;
      }
      setInstallVerified(true);
      setStatus(
        "success",
        `설치 완료 (${result.method}). ${installFiles.length}개 파일 적용.`
      );
      await message("설치가 완료되었습니다", { title: "설치 완료" });
    } catch (err) {
      setStatus("error", `설치 실패: ${err}`);
    } finally {
      setBusy(null);
    }
  };

  const bundleSplitApks = async () => {
    if (!extractResult || !extractResult.is_split) {
      return;
    }
    setBusy("bundle");
    try {
      const path = await invoke<string>("bundle_apks", {
        package: extractResult.package,
        files: extractResult.files.map((f) => f.local_path),
        outputDir: extractResult.output_dir,
      });
      setBundlePath(path);
      setStatus("success", ".apks 번들 생성 완료.");
    } catch (err) {
      setStatus("error", `번들 생성 실패: ${err}`);
    } finally {
      setBusy(null);
    }
  };

  return (
    <div className="app">
      {busyMessage && (
        <div className="overlay">
          <div className="overlay-card">
            <div className="spinner" />
            <p>{busyMessage}</p>
          </div>
        </div>
      )}
      <header className="hero">
        <div>
          <p className="eyebrow">APK Utility</p>
          <h1>APK Extractor</h1>
          <p className="subtitle">
            휴대폰에 설치된 앱을 안전하게 백업하고 필요할 때 다시 복원해줍니다.
          </p>
        </div>
        <div className="hero-meta">
          <div className="meta-card">
            <span>선택된 디바이스</span>
            <strong>{selectedDevice || "없음"}</strong>
            <p>{devices.length} device(s)</p>
          </div>
        </div>
      </header>

      {notice && (
        <div className={`notice ${notice.kind}`}>
          <span>{notice.message}</span>
        </div>
      )}

      {showSetupPage ? (
        <main className="setup-grid">
          <section className="card" style={{ "--delay": "40ms" } as CSSProperties}>
            <header className="card-title">
              <h2>필수 구성 요소</h2>
              <p>설치/복원을 진행하려면 아래 항목을 완료해야 합니다.</p>
            </header>
            <div className="form">
              <div className="checklist">
                <div className="check-item">
                  <span className={`status ${adbReady ? "ok" : "warn"}`}>
                    {adbReady ? "완료" : "필수"}
                  </span>
                  <div>
                    <strong>ADB 경로 설정</strong>
                    <p className="muted">
                      직접 경로를 지정하거나 platform-tools를 다운로드해 주세요.
                    </p>
                  </div>
                </div>
                <div className="check-item">
                  <span className="status ok">완료</span>
                  <div>
                    <strong>WebView 런타임</strong>
                    <p className="muted">
                      데스크톱 앱이 실행 중이므로 런타임은 사용 가능합니다.
                    </p>
                  </div>
                </div>
              </div>
              <button
                className="accent"
                onClick={() => setSetupConfirmed(true)}
                disabled={!adbReady}
              >
                필수 설정 완료
              </button>
            </div>
          </section>

          <section className="card" style={{ "--delay": "80ms" } as CSSProperties}>
            <header className="card-title">
              <h2>환경 설정</h2>
              <p>ADB 경로와 platform-tools 관리</p>
            </header>
            <div className="form">
              <label>
                ADB 경로
                <div className="field-row">
                  <input
                    value={adbPath}
                    onChange={(e) => setAdbPath(e.target.value)}
                    placeholder="adb 또는 platform-tools 경로"
                  />
                  <button className="ghost" onClick={browseAdb}>
                    찾아보기
                  </button>
                </div>
              </label>
              <label>
                platform-tools 다운로드 위치
                <div className="field-row">
                  <input
                    value={toolsDir}
                    onChange={(e) => setToolsDir(e.target.value)}
                    placeholder="다운로드 받을 폴더 선택"
                  />
                  <button className="ghost" onClick={browseToolsDir}>
                    폴더 선택
                  </button>
                </div>
              </label>
              <div className="action-row">
                <button onClick={saveSettings}>설정 저장</button>
                <button onClick={validateAdb} disabled={busy === "adb"}>
                  {busy === "adb" ? "확인 중" : "ADB 확인"}
                </button>
                <button
                  className="accent"
                  onClick={downloadTools}
                  disabled={busy === "download"}
                >
                  {busy === "download" ? "다운로드 중" : "platform-tools 다운로드"}
                </button>
              </div>
            </div>
          </section>

          <section className="card setup-footer">
            <div className="setup-actions">
              <button
                className="accent"
                disabled={!canProceed}
                onClick={() => setShowSetupPage(false)}
              >
                다음
              </button>
            </div>
          </section>
        </main>
      ) : (
        <main className="grid">
        <section className="card wide-card" style={{ "--delay": "80ms" } as CSSProperties}>
          <header className="card-title">
            <h2>디바이스 / 패키지</h2>
            <p>USB 디버깅 기기 및 앱 탐색</p>
          </header>
          <div className="form">
            <label>
              디바이스
              <div className="field-row">
                <select
                  value={selectedDevice}
                  onChange={(e) => {
                    const serial = e.target.value;
                    setSelectedDevice(serial);
                    if (serial) {
                      loadPackages(serial);
                    }
                  }}
                  disabled={!canProceed}
                >
                  <option value="">디바이스 선택</option>
                  {devices.map((device) => (
                    <option key={device.serial} value={device.serial}>
                      {device.serial} ({device.state})
                    </option>
                  ))}
                </select>
                <button onClick={refreshDevices} disabled={busy === "devices" || !canProceed}>
                  {busy === "devices" ? "새로고침" : "디바이스 조회"}
                </button>
              </div>
            </label>
            <label>
              패키지 검색
              <input
                value={packageFilter}
                onChange={(e) => setPackageFilter(e.target.value)}
                placeholder="com.example..."
                disabled={!canProceed}
              />
            </label>
            <label>
              패키지 선택
              <select
                value={selectedPackage}
                onChange={(e) => setSelectedPackage(e.target.value)}
                disabled={!canProceed}
              >
                <option value="">패키지 선택</option>
                {filteredPackages.map((pkg) => (
                  <option key={pkg} value={pkg}>
                    {pkg}
                  </option>
                ))}
              </select>
            </label>
            <div className="action-row">
              <button
                onClick={fetchApkPaths}
                disabled={busy === "paths" || !canProceed}
              >
                {busy === "paths" ? "조회 중" : "APK 경로 확인"}
              </button>
            </div>
            <div className="path-list">
              {apkPaths.length === 0 ? (
                <span className="muted">APK 경로가 아직 없습니다.</span>
              ) : (
                apkPaths.map((path) => (
                  <span key={path} className="path-item">
                    {path}
                  </span>
                ))
              )}
            </div>
          </div>
        </section>

        <section className="card" style={{ "--delay": "140ms" } as CSSProperties}>
          <header className="card-title">
            <h2>APK 추출</h2>
            <p>단일 APK 또는 split APK 세트 백업</p>
          </header>
          <div className="form">
            <label>
              저장 폴더
              <div className="field-row">
                <input
                  value={outputDir}
                  onChange={(e) => setOutputDir(e.target.value)}
                  placeholder="저장할 폴더 선택"
                  disabled={!canProceed}
                />
                <button className="ghost" onClick={browseOutputDir} disabled={!canProceed}>
                  폴더 선택
                </button>
              </div>
            </label>
            <label>
              추출 방식
              <select
                value={extractMethod}
                onChange={(e) => setExtractMethod(e.target.value)}
                disabled={!canProceed}
              >
                {extractMethods.map((method) => (
                  <option key={method.value} value={method.value}>
                    {method.label}
                  </option>
                ))}
              </select>
            </label>
            <button
              className="accent"
              onClick={extractApks}
              disabled={busy === "extract" || !canProceed}
            >
              {busy === "extract" ? "추출 중" : "추출 시작"}
            </button>
            {extractResult && (
              <div className="result">
                <div className="result-header">
                  <strong>{extractResult.package}</strong>
                  <span className={extractResult.is_split ? "tag warn" : "tag ok"}>
                    {extractResult.is_split ? "Split" : "Single"}
                  </span>
                </div>
                <p className="muted">{extractResult.output_dir}</p>
                {extractResult.is_split && (
                  <div className="split-hint">
                    <p>
                      이 앱은 split APK로 설치된 상태입니다. 단일 APK로 합칠 수는 없지만,
                      <strong> .apks 번들로 묶어 원클릭 설치</strong>할 수 있습니다.
                    </p>
                    <div className="action-row">
                      <button
                        className="accent"
                        onClick={bundleSplitApks}
                        disabled={busy === "bundle"}
                      >
                        {busy === "bundle" ? "번들 생성 중" : ".apks 번들 만들기"}
                      </button>
                      {bundlePath && (
                        <span className="muted">생성됨: {bundlePath}</span>
                      )}
                    </div>
                  </div>
                )}
                <div className="file-list">
                  {extractResult.files.map((file) => (
                    <div key={file.local_path} className="file-row">
                      <span>{file.local_path}</span>
                      <em>{file.method}</em>
                    </div>
                  ))}
                </div>
              </div>
            )}
          </div>
        </section>

        <section className="card" style={{ "--delay": "180ms" } as CSSProperties}>
          <header className="card-title">
            <h2>APK 설치</h2>
            <p>단일 또는 split APK 설치/복원</p>
          </header>
          <div className="form">
            <label>
              설치 파일
              <div className="field-row">
                <input
                  value={installFiles.join(";")}
                  onChange={(e) =>
                    setInstallFiles(
                      e.target.value
                        .split(";")
                        .map((item) => item.trim())
                        .filter(Boolean)
                    )
                  }
                  placeholder="APK 파일 선택"
                  disabled={!canProceed}
                />
                <button className="ghost" onClick={browseInstallFiles} disabled={!canProceed}>
                  파일 선택
                </button>
              </div>
            </label>
            <label>
              설치 확인 패키지명 (필수)
              <input
                value={verifyPackage}
                onChange={(e) => setVerifyPackage(e.target.value)}
                placeholder="com.example.app"
                disabled={!canProceed}
              />
            </label>
            <label>
              설치 방식
              <select
                value={installMethod}
                onChange={(e) => setInstallMethod(e.target.value)}
                disabled={!canProceed}
              >
                {installMethods.map((method) => (
                  <option key={method.value} value={method.value}>
                    {method.label}
                  </option>
                ))}
              </select>
            </label>
            <label className="checkbox-row">
              <input
                type="checkbox"
                checked={replaceExisting}
                onChange={(e) => setReplaceExisting(e.target.checked)}
                disabled={!canProceed}
              />
              기존 앱 덮어쓰기 (-r)
            </label>
            <button
              className="accent"
              onClick={installApks}
              disabled={busy === "install" || !canProceed || installVerified}
            >
              {installVerified ? "설치 완료" : busy === "install" ? "설치 중" : "설치 실행"}
            </button>
          </div>
        </section>

        <section className="card span-2" style={{ "--delay": "240ms" } as CSSProperties}>
          <header className="card-title">
            <h2>작업 로그</h2>
            <p>최근 작업 상태와 에러 메시지 확인</p>
          </header>
          <div className="log">
            {logs.length === 0 ? (
              <span className="muted">로그가 아직 없습니다.</span>
            ) : (
              logs.map((entry, index) => (
                <div key={`${entry}-${index}`} className="log-row">
                  {entry}
                </div>
              ))
            )}
          </div>
        </section>
        </main>
      )}

      <footer className="footer">© QA Bulls</footer>
    </div>
  );
}
