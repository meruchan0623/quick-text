//! Diagnostics bundle (§7.1 「可观测性」, S-08): one zip for the developer
//! that never carries phrase content.
//!
//! | Entry | Summary | Full |
//! |---|---|---|
//! | `manifest.json`: redaction, time, entry list, skipped files | yes | yes |
//! | `system.json`: version, build, OS | yes | yes |
//! | `health.json`: health and capability snapshot, log level | yes | yes |
//! | `config-summary.json`: counts and reason codes only | yes | yes |
//! | `logs/quicktext.YYYY-MM-DD.log`: the last 7 days | yes | yes |
//! | `logs/quicktext.YYYY-MM-DD.jsonl`: structured JSONL logs for the last 7 days | yes | yes |
//! | `crashes/crash-*.txt`: the newest crash records | yes | yes |
//! | `active.json`: the active configuration, phrases included | no | yes |
//!
//! Clipboard, selection and detection buffer are never read. In every entry
//! the user name in profile paths is replaced by `%USERNAME%`.
use super::{
    level::LevelState,
    logging::{log_dir, FILE_PREFIX, FILE_SUFFIX, JSONL_SUFFIX, MAX_LOG_FILES},
    redact::redact_user_paths,
};
use crate::{
    app_state::capabilities,
    events::legacy_status,
    store::{
        prefs::{civil_from_days, parse_prefs, utc_stamp},
        replace_file,
    },
};
use quicker_domain::{compile_config, read_stored_config, Config, Severity, StoredConfigError};
use quicker_platform::{
    health::{HealthSnapshot, PauseReasons},
    runtime::Runtime,
    Capability, ExecutionResult, Shared,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

/// Only the newest log bytes of a day are kept beyond this size.
pub const MAX_LOG_BYTES: u64 = 8 * 1024 * 1024;
/// Only the newest crash records are included.
pub const MAX_CRASH_RECORDS: usize = 50;
/// Global terminator names reported by name; anything else counts as `other`.
const KNOWN_TERMINATORS: [&str; 4] = ["space", "tab", "enter", "semicolon"];

/// `export_diagnostics(redaction)`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Redaction {
    /// Logs, crash records, snapshots and the configuration summary.
    #[default]
    Summary,
    /// Summary plus `active.json` with phrase content; only when the user
    /// ticks 「包含短语内容」 in the export dialog.
    Full,
}
impl Redaction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Summary => "summary",
            Self::Full => "full",
        }
    }
}

/// Runtime state the bundle cannot read from the data directory. Built by
/// the command under a brief store lock; tests build it by hand.
pub struct Snapshot {
    pub now: SystemTime,
    pub health: HealthReport,
    pub system: SystemInfo,
    /// Home directories whose user name is replaced, see
    /// [`super::redact::user_homes`].
    pub homes: Vec<String>,
}

/// `health.json`.
#[derive(Serialize)]
pub struct HealthReport {
    /// The runtime's current snapshot (what `get_health` returns).
    pub health: HealthSnapshot,
    pub engine_status: &'static str,
    pub paused: bool,
    pub paused_reasons: PauseReasons,
    pub busy: bool,
    pub revision: u64,
    pub last_result: Option<LastResult>,
    /// Lowered by `health`, as `get_capabilities` reports them.
    pub capabilities: Vec<Capability>,
    pub log_level: LevelState,
}
impl HealthReport {
    /// The report for the engine as it is now: Health, State and the
    /// capability table from the runtime (the same sources as `load_state`
    /// and `get_capabilities`), the last result from `engine`. Takes no
    /// store lock.
    pub fn current(
        runtime: &Runtime,
        engine: &Shared,
        revision: u64,
        log_level: LevelState,
    ) -> Self {
        let health = runtime.health();
        let state = runtime.engine_state();
        let last_result = engine
            .last
            .lock()
            .ok()
            .and_then(|last| last.as_ref().map(LastResult::from));
        Self {
            capabilities: capabilities(&health),
            health,
            engine_status: legacy_status(&state),
            paused: !state.listening,
            paused_reasons: state.paused_reasons,
            busy: state.busy,
            revision,
            last_result,
            log_level,
        }
    }
}

/// The last execution without its rule id and message.
#[derive(Serialize)]
pub struct LastResult {
    pub status: String,
    pub completed_steps: usize,
    pub side_effects: bool,
}
impl From<&ExecutionResult> for LastResult {
    fn from(result: &ExecutionResult) -> Self {
        Self {
            status: code_or_other(&result.status),
            completed_steps: result.completed_steps,
            side_effects: result.side_effects,
        }
    }
}

/// `system.json`.
#[derive(Serialize)]
pub struct SystemInfo {
    pub app_version: &'static str,
    pub build: &'static str,
    pub features: Vec<&'static str>,
    pub os: &'static str,
    pub arch: &'static str,
    pub os_version: Option<String>,
}
impl SystemInfo {
    pub fn current() -> Self {
        let features = [
            ("mock", cfg!(feature = "mock")),
            ("fault-injection", cfg!(feature = "fault-injection")),
        ]
        .into_iter()
        .filter_map(|(name, on)| on.then_some(name))
        .collect();
        Self {
            app_version: env!("CARGO_PKG_VERSION"),
            build: if cfg!(debug_assertions) {
                "debug"
            } else {
                "release"
            },
            features,
            os: std::env::consts::OS,
            arch: std::env::consts::ARCH,
            os_version: os_version(),
        }
    }
}

/// `quicktext-diagnostics-<UTC yyyymmdd-hhmmss>.zip`.
pub fn default_file_name(now: SystemTime) -> String {
    format!("quicktext-diagnostics-{}.zip", utc_stamp(now))
}

#[derive(Serialize)]
struct Manifest<'a> {
    format: u32,
    redaction: Redaction,
    generated_at_utc: String,
    entries: &'a [String],
    skipped: &'a [Skipped],
}

/// A file that was left out, and why (never its content).
#[derive(Serialize)]
struct Skipped {
    file: String,
    reason: String,
}

/// Writes the bundle for `data_dir` into `writer` and returns the writer and
/// the entry names. Only the zip writer itself failing is an error; files
/// that cannot be read are listed in the manifest instead.
pub fn build_bundle<W: Write + Seek>(
    data_dir: &Path,
    redaction: Redaction,
    writer: W,
    snapshot: &Snapshot,
) -> io::Result<(W, Vec<String>)> {
    let mut bundle = Bundle {
        zip: ZipWriter::new(writer),
        homes: &snapshot.homes,
        entries: Vec::new(),
        skipped: Vec::new(),
    };
    bundle.add_json("system.json", &snapshot.system)?;
    bundle.add_json("health.json", &snapshot.health)?;
    bundle.add_json("config-summary.json", &summarize(data_dir))?;
    for (name, path) in recent_logs(&log_dir(data_dir), snapshot.now) {
        match read_tail(&path, MAX_LOG_BYTES) {
            Ok(text) => bundle.add_text(&format!("logs/{name}"), &text)?,
            Err(e) => bundle.skip(name, &e),
        }
    }
    let (crashes, older) = crash_records(data_dir);
    for (name, path) in crashes {
        match fs::read(&path) {
            Ok(bytes) => {
                bundle.add_text(&format!("crashes/{name}"), &String::from_utf8_lossy(&bytes))?
            }
            Err(e) => bundle.skip(name, &e),
        }
    }
    if older > 0 {
        bundle.skipped.push(Skipped {
            file: "crash-*.txt".into(),
            reason: format!("{older} older crash records omitted"),
        });
    }
    if redaction == Redaction::Full {
        // Phrase content on purpose: the plan (§7.1 「可观测性」) has Full add the
        // complete configuration, only when the user ticks 「包含短语内容」 in
        // the export dialog. Logs and crash records above stay as redacted
        // as in Summary.
        match fs::read(data_dir.join("active.json")) {
            Ok(bytes) => bundle.add_text("active.json", &String::from_utf8_lossy(&bytes))?,
            Err(e) => bundle.skip("active.json".into(), &e),
        }
    }
    let mut entries = bundle.entries.clone();
    entries.push("manifest.json".into());
    let skipped = std::mem::take(&mut bundle.skipped);
    let manifest = Manifest {
        format: 1,
        redaction,
        generated_at_utc: utc_stamp(snapshot.now),
        entries: &entries,
        skipped: &skipped,
    };
    bundle.add_json("manifest.json", &manifest)?;
    let writer = bundle.zip.finish().map_err(io::Error::other)?;
    Ok((writer, bundle.entries))
}

/// [`build_bundle`] into `target`. The zip goes to a fresh temp file beside
/// it (`.<name>.<pid>.<random>.tmp`), is synced, then moved over `target` in
/// one step: a file already at `target` is either kept byte for byte or
/// replaced by a complete bundle. On failure only the temp file is removed.
pub fn write_bundle_file(
    target: &Path,
    data_dir: &Path,
    redaction: Redaction,
    snapshot: &Snapshot,
) -> io::Result<Vec<String>> {
    write_replacing(target, |file| file, data_dir, redaction, snapshot)
}

/// The temp file [`write_bundle_file`] writes into; tests wrap it to inject
/// write and sync failures.
trait DurableWrite: Write + Seek {
    fn sync(&mut self) -> io::Result<()>;
}

impl DurableWrite for fs::File {
    fn sync(&mut self) -> io::Result<()> {
        self.sync_all()
    }
}

fn write_replacing<S: DurableWrite>(
    target: &Path,
    wrap: impl FnOnce(fs::File) -> S,
    data_dir: &Path,
    redaction: Redaction,
    snapshot: &Snapshot,
) -> io::Result<Vec<String>> {
    let (temp, file) = create_temp_beside(target)?;
    let written = build_bundle(
        data_dir,
        redaction,
        io::BufWriter::new(wrap(file)),
        snapshot,
    )
    .and_then(|(writer, entries)| {
        let mut sink = writer
            .into_inner()
            .map_err(io::IntoInnerError::into_error)?;
        sink.sync()?;
        // The handle must be closed before Windows lets the file move.
        drop(sink);
        replace_file(&temp, target)?;
        Ok(entries)
    });
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    written
}

/// A new, uniquely named file in the directory of `target`, so the final
/// move stays on one volume and never clobbers anything but `target`.
fn create_temp_beside(target: &Path) -> io::Result<(PathBuf, fs::File)> {
    let name = target.file_name().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "the bundle target has no file name",
        )
    })?;
    let random = uuid::Uuid::new_v4().simple().to_string();
    let mut temp_name = OsString::from(".");
    temp_name.push(name);
    temp_name.push(format!(".{}.{}.tmp", std::process::id(), &random[..12]));
    let temp = target.with_file_name(temp_name);
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    Ok((temp, file))
}

struct Bundle<'a, W: Write + Seek> {
    zip: ZipWriter<W>,
    homes: &'a [String],
    entries: Vec<String>,
    skipped: Vec<Skipped>,
}
impl<W: Write + Seek> Bundle<'_, W> {
    fn add_json(&mut self, name: &str, value: &impl Serialize) -> io::Result<()> {
        let text = serde_json::to_string_pretty(value).map_err(io::Error::other)?;
        self.add_text(name, &text)
    }

    /// Every entry goes through here, so every entry is path-redacted.
    fn add_text(&mut self, name: &str, text: &str) -> io::Result<()> {
        // Logs compress well even at level 1, which keeps a week of verbose
        // logs well inside the 5 s export budget (S-08).
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .compression_level(Some(1));
        self.zip
            .start_file(name, options)
            .map_err(io::Error::other)?;
        self.zip
            .write_all(redact_user_paths(text, self.homes).as_bytes())?;
        self.entries.push(name.into());
        Ok(())
    }

    fn skip(&mut self, file: String, err: &io::Error) {
        self.skipped.push(Skipped {
            file,
            reason: format!("{:?}", err.kind()),
        });
    }
}

/// `(name, path)` of the log files dated within the last [`MAX_LOG_FILES`]
/// days (UTC, as the appender names them), oldest first.
fn recent_logs(dir: &Path, now: SystemTime) -> Vec<(String, std::path::PathBuf)> {
    let today = now
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 86_400) as i64;
    let (y, m, d) = civil_from_days(today - (MAX_LOG_FILES as i64 - 1));
    let oldest = format!("{y:04}-{m:02}-{d:02}");
    let mut logs: Vec<_> = list_dir(dir)
        .filter(|(name, _)| log_date(name).is_some_and(|date| date >= oldest.as_str()))
        .collect();
    logs.sort();
    logs
}

/// The `YYYY-MM-DD` of `quicktext.YYYY-MM-DD.log` or `quicktext.YYYY-MM-DD.jsonl`.
fn log_date(name: &str) -> Option<&str> {
    let rest = name.strip_prefix(FILE_PREFIX)?.strip_prefix('.')?;
    let date = rest
        .strip_suffix(FILE_SUFFIX)
        .or_else(|| rest.strip_suffix(JSONL_SUFFIX))?
        .strip_suffix('.')?;
    let shape_ok = date.len() == 10
        && date.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        });
    shape_ok.then_some(date)
}

/// The newest [`MAX_CRASH_RECORDS`] crash records, oldest first, and how many
/// older ones were left out.
fn crash_records(data_dir: &Path) -> (Vec<(String, std::path::PathBuf)>, usize) {
    let mut records: Vec<_> = list_dir(data_dir)
        .filter(|(name, _)| name.starts_with("crash-") && name.ends_with(".txt"))
        .collect();
    records.sort();
    let older = records.len().saturating_sub(MAX_CRASH_RECORDS);
    (records.split_off(older), older)
}

fn list_dir(dir: &Path) -> impl Iterator<Item = (String, std::path::PathBuf)> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            Some((name, entry.path()))
        })
}

/// The file as text, or only its newest `max_bytes` from a line start.
fn read_tail(path: &Path, max_bytes: u64) -> io::Result<String> {
    let mut file = fs::File::open(path)?;
    let len = file.metadata()?.len();
    let mut bytes = Vec::new();
    if len <= max_bytes {
        file.read_to_end(&mut bytes)?;
        return Ok(String::from_utf8_lossy(&bytes).into_owned());
    }
    file.seek(SeekFrom::Start(len - max_bytes))?;
    file.take(max_bytes).read_to_end(&mut bytes)?;
    let start = bytes
        .iter()
        .position(|&b| b == b'\n')
        .map_or(0, |at| at + 1);
    Ok(format!(
        "[earlier lines omitted: the file has {len} bytes]\n{}",
        String::from_utf8_lossy(&bytes[start..])
    ))
}

/// `config-summary.json`: counts and reason codes, never ids, names,
/// triggers or content.
#[derive(Serialize)]
pub struct ConfigSummary {
    pub active: ConfigFile,
    pub prefs: FileState,
    pub revisions_on_disk: usize,
    pub quarantined_files: usize,
}

#[derive(Serialize)]
pub struct ConfigFile {
    pub file: FileState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counts: Option<ConfigCounts>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum FileState {
    Ok,
    Missing,
    Unreadable {
        kind: String,
        os_code: Option<i32>,
    },
    /// Position only: the parser's message quotes the offending value.
    /// `category` is serde's (`io`, `syntax`, `data`, `eof`) for prefs.json,
    /// and the store loader's reason code (`config_malformed`,
    /// `schema_version`) for active.json. `kind` is there for
    /// `config_malformed` only: the loader's `utf8`, `syntax`, `eof` (cut
    /// short, as a torn write leaves it) or `shape`, which `store.corrupt`
    /// logs with the same line and column.
    Unparsable {
        category: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        kind: Option<&'static str>,
        line: usize,
        column: usize,
    },
    /// active.json written by a newer release. It is not
    /// damaged: the app opens read-only (SafeMode(NewerSchema)) and keeps it.
    NewerSchema {
        version: u64,
    },
}

#[derive(Default, Serialize)]
pub struct ConfigCounts {
    pub schema_version: u32,
    pub revision: u64,
    pub enabled: bool,
    pub rules: usize,
    pub rules_enabled: usize,
    pub groups: usize,
    pub action_types: BTreeMap<String, usize>,
    pub match_kinds: BTreeMap<String, usize>,
    pub trigger_modes: BTreeMap<String, usize>,
    pub parameter_sources: BTreeMap<String, usize>,
    pub notifications_enabled: usize,
    pub terminator_overrides: usize,
    pub ime_erasure_overrides: usize,
    pub global_terminators: BTreeMap<String, usize>,
    pub blacklist_entries: usize,
    pub diagnostics: Vec<DiagnosticCount>,
}

#[derive(Serialize)]
pub struct DiagnosticCount {
    pub code: String,
    pub severity: Severity,
    pub count: usize,
}

pub fn summarize(data_dir: &Path) -> ConfigSummary {
    let names: Vec<String> = list_dir(data_dir).map(|(name, _)| name).collect();
    let revisions_on_disk = list_dir(&data_dir.join("revisions"))
        .filter(|(name, _)| {
            name.strip_suffix(".json")
                .is_some_and(|stem| !stem.is_empty() && stem.bytes().all(|b| b.is_ascii_digit()))
        })
        .count();
    ConfigSummary {
        active: config_file(&data_dir.join("active.json")),
        // Not under the `PREFS_FILE` lock (store/prefs.rs): this only reads.
        // prefs.json is only ever replaced whole (`atomic_json`: temp file,
        // `sync_all`, then rename over it), so the read gets the old file or
        // the new one, never a half-written one; a damaged file a concurrent
        // load quarantines shows up as missing or as the damaged file it was.
        // A stale read costs the bundle this one entry, and nothing is
        // written back.
        prefs: prefs_file(&data_dir.join("prefs.json")).0,
        revisions_on_disk,
        quarantined_files: names
            .iter()
            .filter(|name| name.contains(".corrupt-") && name.ends_with(".json"))
            .count(),
    }
}

/// active.json is read by the store loader's own reader,
/// `read_stored_config` (lenient, past a UTF-8 BOM), so the bundle shows
/// what startup concludes about the same bytes. Only the reading is shared:
/// nothing is migrated, written back or quarantined here.
fn config_file(path: &Path) -> ConfigFile {
    let (file, config) = read_file(path, |bytes| {
        read_stored_config(bytes)
            .map(|stored| stored.config)
            .map_err(|e| stored_config_error(&e))
    });
    ConfigFile {
        file,
        counts: config.as_ref().map(count),
    }
}

/// The loader's verdict under the code, kind, line and column it logs
/// (`store.corrupt`, `store.newer_schema`). Positions count from after a BOM.
fn stored_config_error(e: &StoredConfigError) -> FileState {
    match e {
        StoredConfigError::NewerSchema { version } => FileState::NewerSchema { version: *version },
        StoredConfigError::Malformed { kind, span, .. } => FileState::Unparsable {
            category: e.code(),
            kind: Some(kind.as_str()),
            line: span.line,
            column: span.column,
        },
        StoredConfigError::UnsupportedVersion => FileState::Unparsable {
            category: e.code(),
            kind: None,
            line: 0,
            column: 0,
        },
    }
}

/// prefs.json is parsed by the loader's own `parse_prefs` (it skips a
/// UTF-8 BOM), so the bundle and the app agree on whether it parses. As a
/// `Value`, not `Prefs`: the bundle reports the file, it does not apply it.
fn prefs_file(path: &Path) -> (FileState, Option<serde_json::Value>) {
    read_file(path, |bytes| parse_prefs(bytes).map_err(|e| json_error(&e)))
}

fn json_error(e: &serde_json::Error) -> FileState {
    let category = match e.classify() {
        serde_json::error::Category::Io => "io",
        serde_json::error::Category::Syntax => "syntax",
        serde_json::error::Category::Data => "data",
        serde_json::error::Category::Eof => "eof",
    };
    FileState::Unparsable {
        category,
        kind: None,
        line: e.line(),
        column: e.column(),
    }
}

fn read_file<T>(
    path: &Path,
    parse: impl FnOnce(&[u8]) -> Result<T, FileState>,
) -> (FileState, Option<T>) {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return (FileState::Missing, None),
        Err(e) => {
            let state = FileState::Unreadable {
                kind: format!("{:?}", e.kind()),
                os_code: e.raw_os_error(),
            };
            return (state, None);
        }
    };
    match parse(&bytes) {
        Ok(value) => (FileState::Ok, Some(value)),
        Err(state) => (state, None),
    }
}

fn count(config: &Config) -> ConfigCounts {
    let mut counts = ConfigCounts {
        schema_version: config.version,
        revision: config.revision,
        enabled: config.enabled,
        rules: config.rules.len(),
        blacklist_entries: config.globals.blacklist.len(),
        ..ConfigCounts::default()
    };
    let mut groups = BTreeSet::new();
    for rule in &config.rules {
        counts.rules_enabled += usize::from(rule.enabled);
        if !rule.group.is_empty() {
            groups.insert(rule.group.as_str());
        }
        *counts.action_types.entry(tag(&rule.action)).or_default() += 1;
        *counts
            .match_kinds
            .entry(tag(&rule.match_spec.kind))
            .or_default() += 1;
        *counts
            .trigger_modes
            .entry(tag(&rule.trigger_mode))
            .or_default() += 1;
        *counts
            .parameter_sources
            .entry(tag(&rule.parameter))
            .or_default() += 1;
        counts.notifications_enabled += usize::from(rule.notification.enabled);
        counts.terminator_overrides += usize::from(rule.terminator.is_some());
        counts.ime_erasure_overrides += usize::from(rule.ime_erasure.is_some());
    }
    counts.groups = groups.len();
    for name in &config.globals.terminators {
        let name = if KNOWN_TERMINATORS.contains(&name.as_str()) {
            name.as_str()
        } else {
            "other"
        };
        *counts.global_terminators.entry(name.into()).or_default() += 1;
    }
    if let Err(diagnostics) = compile_config(config) {
        let mut by_code: BTreeMap<(String, bool), (Severity, usize)> = BTreeMap::new();
        for diagnostic in diagnostics {
            let key = (
                code_or_other(&diagnostic.code),
                diagnostic.severity == Severity::Error,
            );
            by_code.entry(key).or_insert((diagnostic.severity, 0)).1 += 1;
        }
        counts.diagnostics = by_code
            .into_iter()
            .map(|((code, _), (severity, count))| DiagnosticCount {
                code,
                severity,
                count,
            })
            .collect();
    }
    counts
}

/// The serde name of a unit variant or the `type` tag of a tagged enum.
fn tag(value: &impl Serialize) -> String {
    let name = match serde_json::to_value(value) {
        Ok(serde_json::Value::String(name)) => name,
        Ok(serde_json::Value::Object(fields)) => match fields.get("type") {
            Some(serde_json::Value::String(name)) => name.clone(),
            _ => String::new(),
        },
        _ => String::new(),
    };
    code_or_other(&name)
}

/// `value` if it looks like a code (`[a-z0-9_]`, at most 64 bytes), else
/// `other`, so a free-form string can never reach the bundle.
fn code_or_other(value: &str) -> String {
    let is_code = !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if is_code { value } else { "other" }.into()
}

/// `major.minor.build` from `RtlGetVersion`, which unlike `GetVersionEx`
/// is not capped by the manifest.
#[cfg(windows)]
fn os_version() -> Option<String> {
    #[repr(C)]
    struct OsVersionInfoW {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform: u32,
        service_pack: [u16; 128],
    }
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn RtlGetVersion(info: *mut OsVersionInfoW) -> i32;
    }
    let mut info = OsVersionInfoW {
        size: size_of::<OsVersionInfoW>() as u32,
        major: 0,
        minor: 0,
        build: 0,
        platform: 0,
        service_pack: [0; 128],
    };
    // SAFETY: `info` is a correctly sized OSVERSIONINFOW with `size` set, as
    // RtlGetVersion requires; it only writes into it.
    let status = unsafe { RtlGetVersion(&mut info) };
    (status == 0).then(|| format!("{}.{}.{}", info.major, info.minor, info.build))
}

#[cfg(not(windows))]
fn os_version() -> Option<String> {
    None
}

#[cfg(test)]
pub mod test_support {
    use super::*;
    use std::io::Cursor;

    /// Every entry of a zip, by name.
    pub fn unzip(bytes: Vec<u8>) -> BTreeMap<String, String> {
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        (0..archive.len())
            .map(|i| {
                let mut file = archive.by_index(i).unwrap();
                let mut text = String::new();
                file.read_to_string(&mut text).unwrap();
                (file.name().unwrap().into_owned(), text)
            })
            .collect()
    }

    /// The entries of a Summary bundle of `data_dir` built now (log files are
    /// dated by the real clock), for privacy tests outside this module.
    pub fn summary_entries(data_dir: &Path) -> BTreeMap<String, String> {
        entries(data_dir, Redaction::Summary)
    }

    /// The entries of a bundle of `data_dir` built now.
    pub fn entries(data_dir: &Path, redaction: Redaction) -> BTreeMap<String, String> {
        let snapshot = Snapshot {
            now: SystemTime::now(),
            health: HealthReport {
                health: HealthSnapshot::default(),
                engine_status: "listening",
                paused: false,
                paused_reasons: PauseReasons::default(),
                busy: false,
                revision: 0,
                last_result: None,
                capabilities: Vec::new(),
                log_level: LevelState::default(),
            },
            system: SystemInfo::current(),
            homes: Vec::new(),
        };
        let (cursor, _) =
            build_bundle(data_dir, redaction, Cursor::new(Vec::new()), &snapshot).unwrap();
        unzip(cursor.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::unzip;
    use super::*;
    use crate::diagnostics::level::LogLevel;
    use quicker_domain::{Action, ContentSource, MatchKind, MatchSpec, OutputMethod, Rule};
    use std::{
        io::Cursor,
        path::PathBuf,
        time::{Duration, Instant, UNIX_EPOCH},
    };

    const SENTINEL: &str = "SENTINEL-bundle-4c1e";
    /// 2026-10-22 10:21:33 UTC.
    const NOW_SECS: u64 = 1_792_664_493;

    fn temp_dir() -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("quicker-bundle-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn snapshot(homes: &[&str]) -> Snapshot {
        Snapshot {
            now: UNIX_EPOCH + Duration::from_secs(NOW_SECS),
            health: HealthReport {
                health: HealthSnapshot::default(),
                engine_status: "listening",
                paused: false,
                paused_reasons: PauseReasons::default(),
                busy: false,
                revision: 3,
                last_result: Some(LastResult::from(&ExecutionResult {
                    id: format!("rule-{SENTINEL}"),
                    status: "failed".into(),
                    message: format!("could not type {SENTINEL}"),
                    completed_steps: 2,
                    side_effects: true,
                })),
                capabilities: vec![Capability {
                    id: "keys".into(),
                    status: quicker_platform::CapabilityStatus::Available,
                    reason: None,
                    available: true,
                }],
                log_level: LevelState {
                    level: LogLevel::Debug,
                    until_ms: Some(1_792_700_000_000),
                },
            },
            system: SystemInfo::current(),
            homes: homes.iter().map(|home| home.to_string()).collect(),
        }
    }

    fn sentinel_config() -> Config {
        Config {
            revision: 3,
            rules: vec![
                Rule {
                    id: format!("id-{SENTINEL}"),
                    enabled: false,
                    group: format!("group-{SENTINEL}"),
                    description: format!("description-{SENTINEL}"),
                    match_spec: MatchSpec {
                        kind: MatchKind::Literal,
                        value: format!("trigger-{SENTINEL}"),
                    },
                    action: Action::Text {
                        method: OutputMethod::Keys,
                        source: ContentSource::inline(format!("body-{SENTINEL}")),
                    },
                    ..Rule::default()
                },
                Rule {
                    id: "second".into(),
                    match_spec: MatchSpec {
                        kind: MatchKind::Regex,
                        value: "(unclosed".into(),
                    },
                    ..Rule::default()
                },
            ],
            ..Config::default()
        }
    }

    /// A data directory with a configuration, prefs, one revision, a
    /// quarantined file, logs from 9 days and two crash records.
    fn populated_dir() -> PathBuf {
        let dir = temp_dir();
        let config = serde_json::to_string_pretty(&sentinel_config()).unwrap();
        fs::write(dir.join("active.json"), &config).unwrap();
        fs::write(dir.join("draft.json"), "{ not json").unwrap();
        fs::write(dir.join("prefs.json"), r#"{"app":{}}"#).unwrap();
        fs::write(dir.join("prefs.corrupt-20261001-000000.json"), "x").unwrap();
        fs::create_dir_all(dir.join("revisions")).unwrap();
        fs::write(dir.join("revisions/2.json"), &config).unwrap();
        fs::write(dir.join("revisions/2.metadata.json"), "[]").unwrap();
        let logs = log_dir(&dir);
        fs::create_dir_all(&logs).unwrap();
        for day in 14..=22 {
            fs::write(
                logs.join(format!("quicktext.2026-10-{day}.log")),
                format!("day {day} at C:\\Users\\alice\\AppData\\Roaming\n"),
            )
            .unwrap();
        }
        fs::write(
            logs.join("quicktext.2026-10-22.jsonl"),
            r#"{"event":"execution.finished","path":"C:\\Users\\alice\\AppData\\Roaming"}"#
                .to_owned()
                + "\n",
        )
        .unwrap();
        fs::write(logs.join("unrelated.txt"), SENTINEL).unwrap();
        fs::write(dir.join("crash-20261020-080000.txt"), "thread: main\n").unwrap();
        fs::write(dir.join("crash-20261021-080000.txt"), "thread: hook\n").unwrap();
        dir
    }

    fn build(dir: &Path, redaction: Redaction, homes: &[&str]) -> BTreeMap<String, String> {
        let (cursor, entries) =
            build_bundle(dir, redaction, Cursor::new(Vec::new()), &snapshot(homes)).unwrap();
        let files = unzip(cursor.into_inner());
        let listed: BTreeSet<_> = entries.into_iter().collect();
        assert_eq!(files.keys().cloned().collect::<BTreeSet<_>>(), listed);
        files
    }

    #[test]
    fn summary_has_the_listed_files_and_no_content() {
        let dir = populated_dir();
        let files = build(&dir, Redaction::Summary, &[]);
        let names: Vec<_> = files.keys().map(String::as_str).collect();
        assert_eq!(
            names,
            [
                "config-summary.json",
                "crashes/crash-20261020-080000.txt",
                "crashes/crash-20261021-080000.txt",
                "health.json",
                "logs/quicktext.2026-10-16.log",
                "logs/quicktext.2026-10-17.log",
                "logs/quicktext.2026-10-18.log",
                "logs/quicktext.2026-10-19.log",
                "logs/quicktext.2026-10-20.log",
                "logs/quicktext.2026-10-21.log",
                "logs/quicktext.2026-10-22.jsonl",
                "logs/quicktext.2026-10-22.log",
                "manifest.json",
                "system.json",
            ]
        );
        for (name, text) in &files {
            assert!(
                !text.contains(SENTINEL),
                "{name} leaks the sentinel:\n{text}"
            );
        }
        let manifest: serde_json::Value = serde_json::from_str(&files["manifest.json"]).unwrap();
        assert_eq!(manifest["redaction"], "summary");
        assert_eq!(manifest["generated_at_utc"], "20261022-102133");
        assert_eq!(manifest["entries"].as_array().unwrap().len(), files.len());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_summary_counts_without_naming_anything() {
        let dir = populated_dir();
        let files = build(&dir, Redaction::Summary, &[]);
        let summary: serde_json::Value =
            serde_json::from_str(&files["config-summary.json"]).unwrap();
        let active = &summary["active"];
        assert_eq!(active["file"]["status"], "ok");
        let counts = &active["counts"];
        assert_eq!(counts["rules"], 2);
        assert_eq!(counts["rules_enabled"], 1);
        assert_eq!(counts["groups"], 1);
        assert_eq!(counts["action_types"]["text"], 1);
        assert_eq!(counts["action_types"]["none"], 1);
        assert_eq!(counts["match_kinds"]["regex"], 1);
        assert_eq!(counts["parameter_sources"]["default_match"], 2);
        assert_eq!(counts["global_terminators"]["semicolon"], 1);
        assert_eq!(counts["diagnostics"][0]["severity"], "error");
        assert!(counts["diagnostics"][0]["count"].as_u64().unwrap() >= 1);
        assert!(summary.get("draft").is_none());
        assert_eq!(summary["prefs"]["status"], "ok");
        assert_eq!(summary["revisions_on_disk"], 1);
        assert_eq!(summary["quarantined_files"], 1);
        let health: serde_json::Value = serde_json::from_str(&files["health.json"]).unwrap();
        assert_eq!(health["last_result"]["status"], "failed");
        assert_eq!(health["log_level"]["level"], "debug");
        assert_eq!(
            health["health"],
            serde_json::json!({ "state": "starting", "components": [] })
        );
        fs::remove_dir_all(dir).unwrap();
    }

    /// Codex I2: `health.json` carries the runtime's live Health (no longer
    /// null), so a busy clipboard shows up in the bundle, and its capability
    /// table is the one `get_capabilities` reports for that Health.
    #[test]
    fn health_json_shows_a_degraded_clipboard() {
        use quicker_platform::{
            health::{Component, ComponentHealth, HealthState, ReasonCode},
            traits::SystemClock,
        };
        use std::sync::Arc;

        let runtime = Runtime::new(Arc::new(SystemClock));
        let engine = Shared::new();
        runtime.attach(&engine);
        let busy = HealthSnapshot {
            state: HealthState::Degraded,
            components: vec![
                ComponentHealth {
                    component: Component::Executor,
                    state: HealthState::Healthy,
                    reason: None,
                    since_ms: 1,
                },
                ComponentHealth {
                    component: Component::Clipboard,
                    state: HealthState::Degraded,
                    reason: Some(ReasonCode::ClipboardBusy),
                    since_ms: 2,
                },
            ],
        };
        runtime.publish_health(busy.clone());
        let mut snapshot = snapshot(&[]);
        snapshot.health = HealthReport::current(&runtime, &engine, 4, LevelState::default());
        let dir = temp_dir();
        let (cursor, _) =
            build_bundle(&dir, Redaction::Summary, Cursor::new(Vec::new()), &snapshot).unwrap();
        let files = unzip(cursor.into_inner());
        let health: serde_json::Value = serde_json::from_str(&files["health.json"]).unwrap();
        assert_eq!(health["health"]["state"], "degraded");
        let clipboard = &health["health"]["components"][1];
        assert_eq!(clipboard["component"], "clipboard");
        assert_eq!(clipboard["state"], "degraded");
        assert_eq!(clipboard["reason"], "clipboard_busy");
        assert_eq!(
            health["capabilities"],
            serde_json::to_value(quicker_platform::capabilities_for(&busy.components)).unwrap()
        );
        // Degraded accepts a resume; the runtime starts manually paused.
        assert_eq!(health["paused"], true);
        assert_eq!(health["paused_reasons"], serde_json::json!(["manual"]));
        assert_eq!(health["engine_status"], "paused");
        assert_eq!(health["revision"], 4);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn full_adds_the_active_configuration() {
        let dir = populated_dir();
        let files = build(&dir, Redaction::Full, &[]);
        let active = &files["active.json"];
        assert!(active.contains(&format!("body-{SENTINEL}")));
        let manifest: serde_json::Value = serde_json::from_str(&files["manifest.json"]).unwrap();
        assert_eq!(manifest["redaction"], "full");
        fs::remove_dir_all(dir).unwrap();
    }

    /// Full carries phrase content in `active.json` only: the logs and crash
    /// records the real sinks wrote while phrases went through panics and
    /// frontend errors are as redacted as in Summary.
    #[test]
    fn full_bundles_carry_phrases_in_the_active_configuration_only() {
        use super::test_support::entries;
        use crate::{
            commands::diagnostics::{record_frontend_error, BundledAssets},
            diagnostics::{logging::test_support::scoped, panic::test_support::panic_into},
        };
        use tracing::level_filters::LevelFilter;

        let dir = temp_dir();
        let config = serde_json::to_string_pretty(&sentinel_config()).unwrap();
        fs::write(dir.join("active.json"), config).unwrap();
        let body = format!("body-{SENTINEL}");
        let failed: Result<(), String> = std::hint::black_box(Err(format!("x\"{body}\"y")));
        let assets = BundledAssets::new([("/assets/index-D3f9Kq_x.js", "a();\n".repeat(5))]);
        let built = scoped(&log_dir(&dir), LevelFilter::TRACE);
        tracing::subscriber::with_default(built.subscriber, || {
            panic_into(&dir, || panic!("could not expand {body}"));
            panic_into(&dir, || failed.clone().unwrap());
            record_frontend_error(
                &assets,
                &format!("TypeError: could not expand {body}"),
                Some(&format!(
                    "    at {SENTINEL} (http://tauri.localhost/assets/{SENTINEL}-D3f9Kq_x.js:1:2)\n\
                     \x20   at {SENTINEL} (http://tauri.localhost/assets/index-D3f9Kq_x.js:3:4)"
                )),
                Some(&body),
            );
        });
        drop(built.guard);

        let files = entries(&dir, Redaction::Full);
        assert!(files["active.json"].contains(&body));
        let text_logs: String = files
            .iter()
            .filter(|(name, _)| name.starts_with("logs/") && name.ends_with(".log"))
            .map(|(_, text)| text.as_str())
            .collect();
        let jsonl_logs: String = files
            .iter()
            .filter(|(name, _)| name.starts_with("logs/") && name.ends_with(".jsonl"))
            .map(|(_, text)| text.as_str())
            .collect();
        assert_eq!(text_logs.matches("app.panic").count(), 2, "{text_logs}");
        assert_eq!(
            text_logs.matches("frontend.error").count(),
            1,
            "{text_logs}"
        );
        assert!(
            text_logs.contains(r#"stack=["D3f9Kq_x.js:3:4"]"#),
            "{text_logs}"
        );
        assert_eq!(jsonl_logs.matches("app.panic").count(), 2, "{jsonl_logs}");
        assert_eq!(
            jsonl_logs.matches("frontend.error").count(),
            1,
            "{jsonl_logs}"
        );
        for line in jsonl_logs.lines() {
            let parsed: serde_json::Value = serde_json::from_str(line).unwrap();
            assert!(parsed["event"].is_string(), "{line}");
        }
        let crashes = files.keys().filter(|name| name.starts_with("crashes/"));
        assert_eq!(crashes.count(), 2);
        for (name, text) in files.iter().filter(|(name, _)| *name != "active.json") {
            assert!(
                !text.contains(SENTINEL),
                "{name} leaks the sentinel:\n{text}"
            );
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn user_names_in_paths_are_replaced_everywhere() {
        let dir = populated_dir();
        let mut config = sentinel_config();
        config.rules[0].action = Action::Open {
            target: r"D:\Profiles\alice\tool.exe".into(),
            args: vec![],
            working_directory: None,
        };
        fs::write(
            dir.join("active.json"),
            serde_json::to_string(&config).unwrap(),
        )
        .unwrap();
        let files = build(&dir, Redaction::Full, &[r"D:\Profiles\alice"]);
        assert!(files["logs/quicktext.2026-10-22.log"].contains(r"C:\Users\%USERNAME%\AppData"));
        assert!(
            files["logs/quicktext.2026-10-22.jsonl"].contains(r"C:\\Users\\%USERNAME%\\AppData")
        );
        assert!(files["active.json"].contains(r"D:\\Profiles\\%USERNAME%\\tool.exe"));
        for (name, text) in &files {
            assert!(!text.contains("alice"), "{name} names the user:\n{text}");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_bundle_file_is_a_complete_zip() {
        let dir = populated_dir();
        let target = dir.join("out.zip");
        let entries = write_bundle_file(&target, &dir, Redaction::Summary, &snapshot(&[])).unwrap();
        let files = unzip(fs::read(&target).unwrap());
        assert_eq!(files.len(), entries.len());
        // A target that cannot be created is an error and leaves nothing.
        let blocked = dir.join("missing-dir").join("out.zip");
        assert!(write_bundle_file(&blocked, &dir, Redaction::Summary, &snapshot(&[])).is_err());
        assert!(!blocked.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    /// The temp file, failing on demand.
    struct Faulty {
        file: fs::File,
        /// Bytes accepted before every write fails; `None` never fails.
        write_budget: Option<usize>,
        fail_sync: bool,
    }

    impl Write for Faulty {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            match &mut self.write_budget {
                Some(0) => Err(io::Error::other("injected write failure")),
                Some(left) => {
                    let n = self.file.write(&buf[..buf.len().min(*left)])?;
                    *left -= n;
                    Ok(n)
                }
                None => self.file.write(buf),
            }
        }

        fn flush(&mut self) -> io::Result<()> {
            self.file.flush()
        }
    }

    impl Seek for Faulty {
        fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
            self.file.seek(pos)
        }
    }

    impl DurableWrite for Faulty {
        fn sync(&mut self) -> io::Result<()> {
            if self.fail_sync {
                return Err(io::Error::other("injected sync failure"));
            }
            self.file.sync_all()
        }
    }

    fn names_in(dir: &Path) -> BTreeSet<String> {
        fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn a_failed_write_or_sync_keeps_the_existing_bundle_and_removes_the_temp_file() {
        const OLD: &[u8] = b"the previous bundle, byte for byte";
        let data = populated_dir();
        let out = temp_dir();
        let target = out.join("bundle.zip");
        let only_target = BTreeSet::from(["bundle.zip".to_string()]);
        for (case, write_budget, fail_sync) in [("write", Some(100), false), ("sync", None, true)] {
            fs::write(&target, OLD).unwrap();
            let mut during = BTreeSet::new();
            let result = write_replacing(
                &target,
                |file| {
                    during = names_in(&out);
                    Faulty {
                        file,
                        write_budget,
                        fail_sync,
                    }
                },
                &data,
                Redaction::Summary,
                &snapshot(&[]),
            );
            let error = result.expect_err(case);
            assert!(
                format!("{error} {error:?}").contains(&format!("injected {case} failure")),
                "{case}: {error:?}"
            );
            assert_eq!(fs::read(&target).unwrap(), OLD, "{case}");
            assert_eq!(names_in(&out), only_target, "{case}");
            // The temp file sat beside the target while it was written.
            let temps: Vec<_> = during.difference(&only_target).collect();
            let prefix = format!(".bundle.zip.{}.", std::process::id());
            assert!(
                temps.len() == 1 && temps[0].starts_with(&prefix) && temps[0].ends_with(".tmp"),
                "{case}: {during:?}"
            );
        }
        fs::remove_dir_all(data).unwrap();
        fs::remove_dir_all(out).unwrap();
    }

    #[test]
    fn an_export_replaces_the_target_whole_or_not_at_all() {
        let data = populated_dir();
        let out = temp_dir();
        let target = out.join("bundle.zip");
        let only_target = BTreeSet::from(["bundle.zip".to_string()]);
        fs::write(&target, b"the previous bundle").unwrap();
        let entries =
            write_bundle_file(&target, &data, Redaction::Summary, &snapshot(&[])).unwrap();
        assert_eq!(unzip(fs::read(&target).unwrap()).len(), entries.len());
        assert_eq!(names_in(&out), only_target);
        // A target the move cannot replace (a directory) keeps it, and the
        // finished temp file is removed.
        fs::remove_file(&target).unwrap();
        fs::create_dir(&target).unwrap();
        assert!(write_bundle_file(&target, &data, Redaction::Summary, &snapshot(&[])).is_err());
        assert!(target.is_dir());
        assert_eq!(names_in(&out), only_target);
        fs::remove_dir_all(data).unwrap();
        fs::remove_dir_all(out).unwrap();
    }

    #[test]
    fn missing_files_and_an_empty_directory_still_make_a_bundle() {
        let dir = temp_dir();
        let files = build(&dir, Redaction::Full, &[]);
        assert!(!files.contains_key("active.json"));
        let summary: serde_json::Value =
            serde_json::from_str(&files["config-summary.json"]).unwrap();
        assert_eq!(summary["active"]["file"]["status"], "missing");
        let manifest: serde_json::Value = serde_json::from_str(&files["manifest.json"]).unwrap();
        assert_eq!(manifest["skipped"][0]["file"], "active.json");
        assert_eq!(manifest["skipped"][0]["reason"], "NotFound");
        fs::remove_dir_all(dir).unwrap();
    }

    /// What Notepad puts at the start of a file it saves as UTF-8.
    const BOM: &[u8] = b"\xEF\xBB\xBF";

    #[test]
    fn prefs_with_a_bom_parse_in_the_bundle_as_they_load() {
        use crate::store::prefs::{load_prefs, Prefs};
        let mut prefs = Prefs::default();
        prefs.app.auto_listen_on_start = true;
        prefs.ui = serde_json::json!({ "theme": "dark" });
        let json = serde_json::to_vec(&prefs).unwrap();
        for bom in [BOM, &b""[..]] {
            let dir = temp_dir();
            let path = dir.join("prefs.json");
            fs::write(&path, [bom, &json[..]].concat()).unwrap();
            let with_bom = !bom.is_empty();
            assert_eq!(summarize(&dir).prefs, FileState::Ok, "BOM: {with_bom}");
            let (state, value) = prefs_file(&path);
            assert_eq!(state, FileState::Ok, "BOM: {with_bom}");
            // The app reads the same file the same way, and keeps it.
            let loaded = load_prefs(&dir).unwrap();
            assert_eq!(loaded, prefs, "BOM: {with_bom}");
            assert_eq!(value, Some(serde_json::to_value(&loaded).unwrap()));
            assert!(path.exists(), "BOM: {with_bom}: quarantined");
            fs::remove_dir_all(dir).unwrap();
        }
        // A damaged file still shows as damaged, with a BOM or without.
        for bom in [BOM, &b""[..]] {
            let dir = temp_dir();
            fs::write(dir.join("prefs.json"), [bom, &b"{\"app\":"[..]].concat()).unwrap();
            let state = serde_json::to_value(summarize(&dir).prefs).unwrap();
            assert_eq!(state["status"], "unparsable", "{state}");
            assert_eq!(state["category"], "eof", "{state}");
            // `category` is already serde's here; `kind` is the config loader's.
            assert!(state.get("kind").is_none(), "{state}");
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn configurations_with_a_bom_read_in_the_bundle_as_they_load() {
        use crate::store::Store;
        let active = sentinel_config();
        let mut draft = sentinel_config();
        draft.rules.push(Rule {
            id: "third".into(),
            ..Rule::default()
        });
        for bom in [BOM, &b""[..]] {
            let with_bom = !bom.is_empty();
            let dir = temp_dir();
            for (name, config) in [("active.json", &active), ("draft.json", &draft)] {
                let json = serde_json::to_vec_pretty(config).unwrap();
                fs::write(dir.join(name), [bom, &json[..]].concat()).unwrap();
            }
            let summary = serde_json::to_value(summarize(&dir)).unwrap();
            // Startup uses active only and archives obsolete unconfirmed content.
            let store = Store::load(dir.clone());
            assert_eq!(store.safe_mode(), None, "BOM: {with_bom}");
            assert_eq!(store.active.rules.len(), 2, "BOM: {with_bom}");
            assert_ne!(
                store.active.rules, draft.rules,
                "legacy draft is never loaded"
            );
            assert_eq!(summarize(&dir).quarantined_files, 0, "BOM: {with_bom}");
            {
                let (name, loaded) = ("active", &store.active);
                let entry = &summary[name];
                assert_eq!(entry["file"]["status"], "ok", "{name}, BOM: {with_bom}");
                assert_eq!(
                    entry["counts"],
                    serde_json::to_value(count(loaded)).unwrap(),
                    "{name}, BOM: {with_bom}"
                );
            }
            assert_eq!(summary["active"]["counts"]["rules"], 2);
            assert!(summary.get("draft").is_none());
            assert!(dir.join("legacy-unconfirmed/draft.json").exists());
            drop(store);
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn a_field_startup_resets_does_not_make_the_configuration_unparsable() {
        use crate::store::Store;
        let mut config = serde_json::to_value(sentinel_config()).unwrap();
        config["enabled"] = "yes".into();
        let dir = temp_dir();
        fs::write(dir.join("active.json"), config.to_string()).unwrap();
        let summary = serde_json::to_value(summarize(&dir)).unwrap();
        // Startup reads it leniently: the field takes its default.
        let store = Store::load(dir.clone());
        assert_eq!(store.safe_mode(), None);
        assert_eq!(summarize(&dir).quarantined_files, 0);
        assert_eq!(summary["active"]["file"]["status"], "ok");
        assert_eq!(
            summary["active"]["counts"],
            serde_json::to_value(count(&store.active)).unwrap()
        );
        drop(store);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn damaged_configurations_are_unparsable_where_the_loader_says() {
        let damaged = &b"{\"version\":1,\n\"rules\":["[..];
        for bom in [BOM, &b""[..]] {
            let with_bom = !bom.is_empty();
            let dir = temp_dir();
            let bytes = [bom, damaged].concat();
            fs::write(dir.join("active.json"), &bytes).unwrap();
            fs::write(dir.join("draft.json"), &bytes).unwrap();
            let loader = read_stored_config(&bytes).unwrap_err().diagnostic();
            let summary = serde_json::to_value(summarize(&dir)).unwrap();
            {
                let name = "active";
                let file = &summary[name]["file"];
                assert_eq!(file["status"], "unparsable", "{name}, BOM: {with_bom}");
                assert_eq!(file["category"], loader.code, "{name}, BOM: {with_bom}");
                assert_eq!(file["category"], "config_malformed");
                // Counted after the BOM, as the loader counts.
                assert_eq!(file["line"], loader.span.line, "{name}, BOM: {with_bom}");
                assert_eq!(
                    file["column"], loader.span.column,
                    "{name}, BOM: {with_bom}"
                );
                assert_eq!(file["line"], 2, "{name}, BOM: {with_bom}");
                assert_eq!(file["column"], 9, "{name}, BOM: {with_bom}");
                assert!(summary[name].get("counts").is_none());
            }
            fs::remove_dir_all(dir).unwrap();
        }
    }

    /// The bundle and the startup log name the same damage in the same file:
    /// kind, line and column. A file cut short (`eof`, what a torn write
    /// leaves) must not read as a plain syntax error.
    #[test]
    fn the_bundle_and_the_startup_log_name_the_same_damage() {
        use crate::diagnostics::logging::test_support::{read_logs, scoped};
        use crate::store::Store;
        use tracing::level_filters::LevelFilter;

        type Case<'a> = (&'a [u8], &'a str, Option<&'a str>, usize, usize);
        let cases: [Case; 5] = [
            (
                b"{\"version\":1,\n\"rules\":[",
                "config_malformed",
                Some("eof"),
                2,
                9,
            ),
            (
                b"{\"version\":1,\n\"rules\":]}",
                "config_malformed",
                Some("syntax"),
                2,
                9,
            ),
            (
                b"{\"version\":1,\"x\":\"\xc3\"}",
                "config_malformed",
                Some("utf8"),
                0,
                0,
            ),
            (b"[]", "config_malformed", Some("shape"), 0, 0),
            (b"{\"version\":0}", "schema_version", None, 0, 0),
        ];
        for (damaged, category, kind, line, column) in cases {
            for bom in [BOM, &b""[..]] {
                let with_bom = !bom.is_empty();
                let dir = temp_dir();
                let bytes = [bom, damaged].concat();
                fs::write(dir.join("active.json"), &bytes).unwrap();
                fs::write(dir.join("draft.json"), &bytes).unwrap();
                // Taken first: startup quarantines both files.
                let summary = serde_json::to_value(summarize(&dir)).unwrap();
                let built = scoped(&log_dir(&dir), LevelFilter::TRACE);
                tracing::subscriber::with_default(built.subscriber, || {
                    drop(Store::load(dir.clone()));
                });
                drop(built.guard);
                let log = read_logs(&log_dir(&dir));
                {
                    let name = "active";
                    let at = format!("{name}, {category} {kind:?}, BOM: {with_bom}");
                    let file = &summary[name]["file"];
                    assert_eq!(file["status"], "unparsable", "{at}");
                    assert_eq!(file["category"], category, "{at}");
                    assert_eq!(file.get("kind").and_then(|k| k.as_str()), kind, "{at}");
                    assert_eq!(file["line"], line, "{at}");
                    assert_eq!(file["column"], column, "{at}");
                    let logged = |field| corrupt_field(&log, &format!("{name}.json"), field);
                    assert_eq!(logged("code"), Some(category), "{at}\n{log}");
                    assert_eq!(logged("kind"), kind, "{at}\n{log}");
                    let position = (logged("line"), logged("column"));
                    let shown = (line.to_string(), column.to_string());
                    assert_eq!(
                        position,
                        (Some(shown.0.as_str()), Some(shown.1.as_str())),
                        "{at}\n{log}"
                    );
                }
                fs::remove_dir_all(dir).unwrap();
            }
        }
    }

    /// `field` of the first `store.corrupt` event for `file`, unquoted.
    fn corrupt_field<'a>(log: &'a str, file: &str, field: &str) -> Option<&'a str> {
        let file = format!(" file={file} ");
        let entry = log
            .lines()
            .find(|entry| entry.contains("event=\"store.corrupt\"") && entry.contains(&file))?;
        let start = entry.find(&format!(" {field}="))? + field.len() + 2;
        entry[start..]
            .split(' ')
            .next()
            .map(|v| v.trim_matches('"'))
    }

    #[test]
    fn a_configuration_from_a_newer_release_shows_as_newer_not_damaged() {
        use crate::{error::SafeModeReason, store::Store};
        let version = u64::from(quicker_domain::SUPPORTED_SCHEMA_VERSION) + 1;
        let mut newer = serde_json::to_value(sentinel_config()).unwrap();
        newer["version"] = version.into();
        let json = serde_json::to_vec(&newer).unwrap();
        for bom in [BOM, &b""[..]] {
            let with_bom = !bom.is_empty();
            let dir = temp_dir();
            fs::write(dir.join("active.json"), [bom, &json[..]].concat()).unwrap();
            let summary = serde_json::to_value(summarize(&dir)).unwrap();
            assert_eq!(
                summary["active"],
                serde_json::json!({ "file": { "status": "newer_schema", "version": version } }),
                "BOM: {with_bom}"
            );
            // Startup opens read-only and leaves the file where it is.
            let store = Store::load(dir.clone());
            assert_eq!(store.safe_mode(), Some(SafeModeReason::NewerSchema));
            assert!(dir.join("active.json").exists(), "BOM: {with_bom}");
            drop(store);
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn only_the_newest_crash_records_and_log_tail_are_kept() {
        let dir = temp_dir();
        for n in 0..MAX_CRASH_RECORDS + 3 {
            fs::write(dir.join(format!("crash-20261022-{n:06}.txt")), "x").unwrap();
        }
        let files = build(&dir, Redaction::Summary, &[]);
        let crashes: Vec<_> = files
            .keys()
            .filter(|name| name.starts_with("crashes/"))
            .collect();
        assert_eq!(crashes.len(), MAX_CRASH_RECORDS);
        assert_eq!(crashes[0], "crashes/crash-20261022-000003.txt");
        assert!(files["manifest.json"].contains("3 older crash records omitted"));

        let log = dir.join("big.log");
        fs::write(&log, "first line\nsecond line\nthird line\n").unwrap();
        let tail = read_tail(&log, 15).unwrap();
        assert_eq!(
            tail,
            "[earlier lines omitted: the file has 34 bytes]\nthird line\n"
        );
        assert_eq!(
            read_tail(&log, 1000).unwrap(),
            "first line\nsecond line\nthird line\n"
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn log_names_and_codes_are_validated() {
        assert_eq!(log_date("quicktext.2026-10-22.log"), Some("2026-10-22"));
        assert_eq!(log_date("quicktext.2026-10-22.jsonl"), Some("2026-10-22"));
        for name in [
            "quicktext.2026-10-22.log.bak",
            "quicktext.2026-10-22.jsonl.bak",
            "quicktext.2026-1-22.log",
            "other.2026-10-22.log",
            "other.2026-10-22.jsonl",
            "quicktext.log",
            "quicktext.jsonl",
        ] {
            assert_eq!(log_date(name), None, "{name}");
        }
        assert_eq!(code_or_other("regex_invalid"), "regex_invalid");
        assert_eq!(code_or_other("Hello world"), "other");
        assert_eq!(code_or_other(""), "other");
        assert_eq!(
            default_file_name(UNIX_EPOCH + Duration::from_secs(NOW_SECS)),
            "quicktext-diagnostics-20261022-102133.zip"
        );
    }

    /// S-08 privacy test, store half: phrase content goes through every store
    /// path that logs (save, publish, rollback, a rejected save, an internal
    /// error, prefs quarantine, a log level change) with the most verbose
    /// level on a real log file. Neither the log nor a Summary bundle of the
    /// same data directory may contain it. The "100 executions" half needs
    /// the executor (P1a).
    #[test]
    fn phrase_content_never_reaches_the_log_or_the_summary_bundle() {
        use crate::diagnostics::{
            level::LogLevelControl,
            logging::test_support::{read_logs, scoped},
        };
        use crate::store::{prefs::load_prefs, Store};
        use std::sync::Arc;
        use tracing::level_filters::LevelFilter;

        let dir = temp_dir();
        let built = scoped(&log_dir(&dir), LevelFilter::TRACE);
        tracing::subscriber::with_default(built.subscriber, || {
            tracing::info!(event = "test.start", "privacy test");
            let mut store = Store::load(dir.clone());
            let mut config = sentinel_config();
            config.rules[0].enabled = true;
            config.rules[0].notification.enabled = true;
            config.rules[0].notification.message = format!("notify-{SENTINEL}");
            config.rules[1].match_spec.value = format!("literal-{SENTINEL}");
            config.rules[1].match_spec.kind = MatchKind::Literal;
            store.publish(config.clone()).unwrap();
            store.publish(config.clone()).unwrap();
            config.rules[0].description = format!("edited-{SENTINEL}");
            store.publish(config.clone()).unwrap();
            store.publish(config.clone()).unwrap();
            store.rollback_previous().unwrap();
            let mut invalid = config.clone();
            invalid.rules[1].match_spec = MatchSpec {
                kind: MatchKind::Regex,
                value: format!("({SENTINEL}"),
            };
            assert!(store.publish(invalid).is_err());
            store.active.revision = u64::MAX;
            assert!(store.publish(config).is_err());

            fs::write(dir.join("prefs.json"), format!("{{\"app\": {SENTINEL}")).unwrap();
            assert!(load_prefs(&dir).is_ok());
            let control = LogLevelControl::start(
                dir.clone(),
                Arc::new(quicker_platform::traits::SystemClock),
                Arc::new(|_| {}),
            );
            control.set(LogLevel::Debug, Some(1.0)).unwrap();
            drop(control);
        });
        drop(built.guard);

        let log = read_logs(&log_dir(&dir));
        for expected in [
            "test.start",
            "command.internal",
            "store.quarantine",
            "log.level_set",
        ] {
            assert!(
                log.contains(expected),
                "{expected} missing from the log:\n{log}"
            );
        }
        assert!(
            !log.contains(SENTINEL),
            "the log leaks the sentinel:\n{log}"
        );
        // The data directory does hold the sentinel (configuration,
        // revisions, the quarantined prefs), so the bundle has to filter.
        assert!(fs::read_to_string(dir.join("active.json"))
            .unwrap()
            .contains(SENTINEL));

        // The log file is dated by the real clock.
        let mut now = snapshot(&[]);
        now.now = SystemTime::now();
        let (cursor, _) =
            build_bundle(&dir, Redaction::Summary, Cursor::new(Vec::new()), &now).unwrap();
        let files = unzip(cursor.into_inner());
        assert!(files.keys().any(|name| name.starts_with("logs/")));
        for (name, text) in &files {
            assert!(
                !text.contains(SENTINEL),
                "{name} leaks the sentinel:\n{text}"
            );
        }
        fs::remove_dir_all(dir).unwrap();
    }

    /// S-08: export < 5 s. A week of 2 MiB logs stands in for verbose days.
    #[test]
    fn a_week_of_logs_is_bundled_well_inside_the_budget() {
        let dir = temp_dir();
        let logs = log_dir(&dir);
        fs::create_dir_all(&logs).unwrap();
        let line = "2026-10-22T10:21:33.000000Z  INFO quicktext::store: event=\"store.publish\" revision=3 rules=120 elapsed_ms=4\n";
        let day = line.repeat(2 * 1024 * 1024 / line.len());
        for d in 16..=22 {
            fs::write(logs.join(format!("quicktext.2026-10-{d}.log")), &day).unwrap();
        }
        fs::write(
            dir.join("active.json"),
            serde_json::to_string(&sentinel_config()).unwrap(),
        )
        .unwrap();
        let started = Instant::now();
        let (cursor, entries) = build_bundle(
            &dir,
            Redaction::Full,
            Cursor::new(Vec::new()),
            &snapshot(&[r"C:\Users\alice"]),
        )
        .unwrap();
        let elapsed = started.elapsed();
        assert_eq!(
            entries
                .iter()
                .filter(|name| name.starts_with("logs/"))
                .count(),
            7
        );
        assert!(elapsed < Duration::from_secs(5), "took {elapsed:?}");
        eprintln!(
            "bundle of {} MiB logs: {elapsed:?}, {} KiB zip",
            7 * 2,
            cursor.into_inner().len() / 1024
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
