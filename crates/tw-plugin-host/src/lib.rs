//! Finds installed plugins and runs each as its own process.
//!
//! Plugins live in one folder each, with `manifest.json` at the root. They come
//! from three places, searched in this order:
//!
//! 1. folders in `$TYPEWHISPER_PLUGIN_PATH` (colon-separated, for development),
//! 2. the user's plugin folder, filled by the in-app catalog,
//! 3. system folders: Flatpak extensions, each mounted at `/app/plugins/<Name>`
//!    with the plugin folder inside, and distribution packages under
//!    `/usr/lib/typewhisper/plugins`.
//!
//! A copy is passed over when its manifest cannot be read, its ID is not
//! allowed, it speaks another protocol version, its executable lies outside
//! its folder, it needs a newer app, or it is not built for this computer's
//! processor. Of the copies left, for the same plugin ID the highest version
//! wins; on a tie a system copy wins. So a newer copy that cannot run never
//! hides an older one that can.
//!
//! Each plugin runs in its own process group. When the host stops a plugin,
//! it kills the whole group, so a wrapper script that starts the real engine
//! without `exec`, and any helper the plugin started, end with it. A plugin
//! that leaves its group with `setsid` or `setpgid` escapes this.

use std::cmp::Ordering;
use std::io::{self, BufReader, BufWriter};
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, WaitId, WaitIdOptions};
use serde_json::{Value, json};
use tw_plugin_protocol::{
    CAPABILITY_SETTINGS, DEFAULT_TRANSCRIPTION_BASE, Frame, Manifest, PROTOCOL_VERSION,
    PluginSettings, SETTINGS_UPDATE, SpokenLanguages, TranscriptionOptions, is_valid_plugin_id,
    read_frame, write_frame,
};

/// Mount point of the `com.typewhisper.TypeWhisper.Plugin` extension point.
/// flatpak-builder writes its own `manifest.json` at the root of every
/// extension, so each extension holds its plugin folders one level down.
pub const FLATPAK_EXTENSIONS_DIR: &str = "/app/plugins";

pub const SYSTEM_PLUGIN_DIRS: &[&str] = &[
    "/usr/lib/typewhisper/plugins",
    "/usr/local/lib/typewhisper/plugins",
];

#[derive(Debug, Clone)]
pub struct InstalledPlugin {
    pub manifest: Manifest,
    pub dir: PathBuf,
    pub is_system: bool,
}

impl InstalledPlugin {
    pub fn executable(&self) -> PathBuf {
        self.dir.join(&self.manifest.executable)
    }
}

/// Search folders: development folders first, then the user folder, then system folders.
pub fn plugin_dirs(user_dir: &Path) -> Vec<(PathBuf, bool)> {
    let mut dirs: Vec<(PathBuf, bool)> = std::env::var("TYPEWHISPER_PLUGIN_PATH")
        .ok()
        .map(|value| {
            value
                .split(':')
                .filter(|s| !s.is_empty())
                .map(|s| (PathBuf::from(s), false))
                .collect()
        })
        .unwrap_or_default();
    dirs.push((user_dir.to_path_buf(), false));
    dirs.extend(
        subfolders(Path::new(FLATPAK_EXTENSIONS_DIR))
            .into_iter()
            .map(|d| (d, true)),
    );
    dirs.extend(SYSTEM_PLUGIN_DIRS.iter().map(|d| (PathBuf::from(d), true)));
    dirs
}

/// The folders directly inside `dir`, sorted, or none if it does not exist.
fn subfolders(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    found.sort();
    found
}

/// What [`discover`] found.
#[derive(Debug, Default)]
pub struct Discovery {
    /// The copy to run of each plugin, by ID.
    pub plugins: Vec<InstalledPlugin>,
    /// Every plugin folder that was passed over, in search order, also those
    /// of plugins that have a usable copy elsewhere. Log them; show the user
    /// [`Discovery::cannot_run`].
    pub skipped: Vec<SkippedPlugin>,
}

/// A plugin folder whose plugin cannot run here.
#[derive(Debug, Clone)]
pub struct SkippedPlugin {
    pub dir: PathBuf,
    pub is_system: bool,
    /// As far as the manifest says; it may be broken.
    pub id: Option<String>,
    pub name: Option<String>,
    pub version: Option<String>,
    /// As far as the manifest says; empty when it names none or cannot be read.
    pub categories: Vec<String>,
    pub reason: SkipReason,
}

impl SkippedPlugin {
    /// Whether it may be a speech engine: its manifest says so, or says
    /// nothing readable about what it does.
    pub fn may_transcribe(&self) -> bool {
        self.categories.is_empty() || self.categories.iter().any(|c| c == "transcription")
    }

    /// The plugin's name, or its folder's when the manifest names none.
    pub fn title(&self) -> String {
        self.name.clone().unwrap_or_else(|| {
            self.dir.file_name().map_or_else(
                || self.dir.display().to_string(),
                |name| name.to_string_lossy().into_owned(),
            )
        })
    }
}

impl std::fmt::Display for SkippedPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.dir.display())?;
        if let Some(id) = &self.id {
            write!(f, " ({id:?}")?;
            if let Some(version) = &self.version {
                write!(f, " {version:?}")?;
            }
            write!(f, ")")?;
        }
        write!(f, ": {}", self.reason)
    }
}

/// Why a plugin cannot run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkipReason {
    /// It needs a newer app than this one.
    NeedsNewerApp { required: String },
    /// It is not built for this computer's processor, named as in
    /// [`Manifest::architectures`].
    OtherArchitecture { host: String },
    /// A mistake of the plugin's maker: a manifest that cannot be read, an ID
    /// that is not allowed, another protocol version, or an executable outside
    /// the plugin's folder. Says which, in English, for the log.
    InvalidManifest(String),
}

impl std::fmt::Display for SkipReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SkipReason::NeedsNewerApp { required } => {
                write!(f, "needs TypeWhisper {required} or newer")
            }
            SkipReason::OtherArchitecture { host } => {
                write!(f, "not built for this processor ({host})")
            }
            SkipReason::InvalidManifest(detail) => write!(f, "{detail}"),
        }
    }
}

impl Discovery {
    /// The skipped plugins the user should hear of: one copy of each plugin
    /// that has no usable copy, the newest, and manifests without an ID that
    /// the user or a developer put in place. A copy that a usable one stands
    /// in for needs nothing from the user; the log names it.
    pub fn cannot_run(&self) -> Vec<&SkippedPlugin> {
        let mut shown: Vec<&SkippedPlugin> = Vec::new();
        for skipped in &self.skipped {
            let Some(id) = &skipped.id else {
                if !skipped.is_system {
                    shown.push(skipped);
                }
                continue;
            };
            if self.plugins.iter().any(|p| &p.manifest.id == id) {
                continue;
            }
            match shown.iter_mut().find(|s| s.id.as_ref() == Some(id)) {
                Some(existing) => {
                    let newer = compare_versions(
                        skipped.version.as_deref().unwrap_or(""),
                        existing.version.as_deref().unwrap_or(""),
                    ) == Ordering::Greater;
                    if newer {
                        *existing = skipped;
                    }
                }
                None => shown.push(skipped),
            }
        }
        shown
    }
}

/// This computer's processor, named as in [`Manifest::architectures`]: `x64`
/// and `arm64` as in the Windows plugin catalog, any other by Rust's name.
pub fn host_architecture() -> &'static str {
    architecture_name(std::env::consts::ARCH)
}

fn architecture_name(rust_arch: &'static str) -> &'static str {
    match rust_arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    }
}

/// Reads every `*/manifest.json` below the given folders, and keeps the
/// plugins that can run with this app, `host_version`, on this computer.
/// Incompatible copies are passed over before the versions are compared, so
/// that a newer one cannot stand in for an older one that works.
pub fn discover(dirs: &[(PathBuf, bool)], host_version: &str) -> Discovery {
    discover_for(dirs, host_version, host_architecture())
}

fn discover_for(dirs: &[(PathBuf, bool)], host_version: &str, arch: &str) -> Discovery {
    let mut found = Discovery::default();
    for (root, is_system) in dirs {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        let mut folders: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        // The same order on every start, for the same choice and the same log.
        folders.sort();
        for dir in folders {
            let candidate = match check(&dir, *is_system, host_version, arch) {
                Checked::NoPlugin => continue,
                Checked::Skipped(skipped) => {
                    found.skipped.push(skipped);
                    continue;
                }
                Checked::Usable(plugin) => *plugin,
            };
            match found
                .plugins
                .iter_mut()
                .find(|p| p.manifest.id == candidate.manifest.id)
            {
                Some(existing) if prefer(&candidate, existing) => *existing = candidate,
                Some(_) => {}
                None => found.plugins.push(candidate),
            }
        }
    }
    found
        .plugins
        .sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
    found
}

enum Checked {
    /// The folder has no `manifest.json`, as the `share` folder of a Flatpak
    /// extension.
    NoPlugin,
    Skipped(SkippedPlugin),
    Usable(Box<InstalledPlugin>),
}

/// Reads one folder's manifest and checks that its plugin can run here.
fn check(dir: &Path, is_system: bool, host_version: &str, arch: &str) -> Checked {
    let skipped = |value: Option<&Value>, reason| {
        let text = |key: &str| {
            value
                .and_then(|v| v.get(key))
                .and_then(Value::as_str)
                .map(str::to_owned)
        };
        Checked::Skipped(SkippedPlugin {
            dir: dir.to_path_buf(),
            is_system,
            id: text("id"),
            name: text("name"),
            version: text("version"),
            categories: value
                .and_then(|v| v.get("categories"))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
            reason,
        })
    };
    let text = match std::fs::read_to_string(dir.join("manifest.json")) {
        Ok(text) => text,
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            return Checked::NoPlugin;
        }
        Err(error) => {
            let reason =
                SkipReason::InvalidManifest(format!("manifest.json cannot be read: {error}"));
            return skipped(None, reason);
        }
    };
    let value = serde_json::from_str::<Value>(&text).ok();
    let manifest = match serde_json::from_str::<Manifest>(&text) {
        Ok(manifest) => manifest,
        Err(error) => {
            let reason =
                SkipReason::InvalidManifest(format!("manifest.json is not valid: {error}"));
            return skipped(value.as_ref(), reason);
        }
    };
    let invalid = |detail: String| skipped(value.as_ref(), SkipReason::InvalidManifest(detail));
    if !is_valid_plugin_id(&manifest.id) {
        return invalid(format!("the plugin ID {:?} is not allowed", manifest.id));
    }
    if manifest.protocol_version != PROTOCOL_VERSION {
        return invalid(format!(
            "it speaks plugin protocol {}, the app speaks {PROTOCOL_VERSION}",
            manifest.protocol_version
        ));
    }
    if !is_inside(&manifest.executable) {
        return invalid(format!(
            "its executable {:?} lies outside its folder",
            manifest.executable
        ));
    }
    if compare_versions(&manifest.min_host_version, host_version) == Ordering::Greater {
        let required = manifest.min_host_version.clone();
        return skipped(value.as_ref(), SkipReason::NeedsNewerApp { required });
    }
    if !manifest
        .architectures
        .iter()
        .any(|a| a.eq_ignore_ascii_case(arch))
    {
        let host = arch.to_owned();
        return skipped(value.as_ref(), SkipReason::OtherArchitecture { host });
    }
    Checked::Usable(Box::new(InstalledPlugin {
        manifest,
        dir: dir.to_path_buf(),
        is_system,
    }))
}

/// A relative path that cannot leave the plugin folder.
fn is_inside(path: &str) -> bool {
    let path = Path::new(path);
    !path.as_os_str().is_empty() && path.components().all(|c| matches!(c, Component::Normal(_)))
}

fn prefer(candidate: &InstalledPlugin, existing: &InstalledPlugin) -> bool {
    match compare_versions(&candidate.manifest.version, &existing.manifest.version) {
        Ordering::Greater => true,
        Ordering::Less => false,
        Ordering::Equal => candidate.is_system && !existing.is_system,
    }
}

/// Compares versions such as `1.10.0`, part by part as numbers; missing or
/// non-numeric parts count as 0. As in Semantic Versioning, build metadata
/// after `+` is ignored, and a pre-release such as `1.0.0-beta.2` comes
/// before its release, its own parts compared as numbers when both are, and
/// otherwise as text.
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let split = |v: &str| {
        let v = v.split_once('+').map_or(v, |(v, _)| v);
        match v.split_once('-') {
            Some((core, pre)) => (core.to_owned(), Some(pre.to_owned())),
            None => (v.to_owned(), None),
        }
    };
    let ((a_core, a_pre), (b_core, b_pre)) = (split(a.trim()), split(b.trim()));
    let parse = |v: &str| {
        v.split('.')
            .map(|p| p.parse::<u64>().unwrap_or(0))
            .collect::<Vec<_>>()
    };
    let (a_parts, b_parts) = (parse(&a_core), parse(&b_core));
    for i in 0..a_parts.len().max(b_parts.len()) {
        match a_parts
            .get(i)
            .unwrap_or(&0)
            .cmp(b_parts.get(i).unwrap_or(&0))
        {
            Ordering::Equal => continue,
            other => return other,
        }
    }
    match (a_pre, b_pre) {
        (None, None) => Ordering::Equal,
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (Some(a), Some(b)) => compare_pre_releases(&a, &b),
    }
}

/// Semantic Versioning's order of pre-releases: numbers below words, a
/// shorter list below a longer one that starts the same.
fn compare_pre_releases(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.split('.'), b.split('.'));
    loop {
        let order = match (a.next(), b.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => match (x.parse::<u64>(), y.parse::<u64>()) {
                (Ok(x), Ok(y)) => x.cmp(&y),
                (Ok(_), Err(_)) => Ordering::Less,
                (Err(_), Ok(_)) => Ordering::Greater,
                (Err(_), Err(_)) => x.cmp(y),
            },
        };
        if order != Ordering::Equal {
            return order;
        }
    }
}

#[derive(Debug)]
pub enum PluginError {
    Io(io::Error),
    /// The plugin answered with a JSON-RPC error. `kind` is one of the names in
    /// [`tw_plugin_protocol::error_kind`] when the plugin sent one.
    Plugin {
        code: i64,
        message: String,
        kind: Option<String>,
        /// The service's own words, when the plugin passed them on.
        detail: Option<String>,
    },
    /// The plugin closed its output or sent something that is not a response.
    Protocol(String),
    /// The plugin did not answer in time, so the host stopped it. Names the
    /// request, or `transcription` for [`PluginProcess::transcribe`].
    TimedOut(String),
}

impl std::fmt::Display for PluginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PluginError::Io(e) => write!(f, "plugin process: {e}"),
            PluginError::Plugin { message, .. } => write!(f, "{message}"),
            PluginError::Protocol(m) => write!(f, "plugin protocol: {m}"),
            PluginError::TimedOut(m) => write!(f, "plugin timed out during {m} and was stopped"),
        }
    }
}

impl From<io::Error> for PluginError {
    fn from(e: io::Error) -> Self {
        PluginError::Io(e)
    }
}

/// How long a plugin may take before the host stops it. A plugin that hangs
/// would otherwise keep its output open and block the caller for good.
#[derive(Debug, Clone, Copy)]
struct Limits {
    /// `initialize`, `transcription.begin` and any request not listed below.
    quick: Duration,
    /// `transcription.loadModel`.
    load_model: Duration,
    /// The longest silence during `models.download`; every notification restarts it.
    download_silence: Duration,
    /// A whole transcription may take this plus `transcribe_per_audio` times the
    /// length of its audio.
    transcribe_base: Duration,
    transcribe_per_audio: u32,
}

impl Limits {
    const DEFAULT: Limits = Limits {
        // Parakeet's `initialize` only checks which model files exist; 30 s leaves room
        // for starting the process from a cold disk on a busy machine.
        quick: Duration::from_secs(30),
        // Parakeet loads its 670 MB model in 1 to 2 s; two minutes also covers a slow
        // disk and a slow CPU.
        load_model: Duration::from_secs(120),
        // Parakeet reports every 1 % (about 5 MB) and stays silent while it unpacks, so
        // ten minutes are enough for a line of about 8 KB/s and a slow unpack.
        download_silence: Duration::from_secs(600),
        // Parakeet decodes 20 to 30 times faster than real time; real time plus 30 s
        // also covers a CPU many times slower and a cold first call.
        transcribe_base: DEFAULT_TRANSCRIPTION_BASE,
        transcribe_per_audio: 1,
    };

    fn of(&self, method: &str) -> Limit {
        match method {
            "transcription.loadModel" => Limit::Total(self.load_model),
            "models.download" => Limit::Silence(self.download_silence),
            _ => Limit::Total(self.quick),
        }
    }

    /// Takes the transcription time a plugin asks for in `initialize`:
    ///
    /// ```json
    /// "transcriptionTimeout": {"baseSeconds": 180, "audioFactor": 3}
    /// ```
    ///
    /// Whisper's large models need many seconds per 30-second window on a CPU.
    /// The limits only grow, and only up to a cap, so that no plugin can switch
    /// the watchdog off.
    fn with_plugin_request(self, info: &Value) -> Limits {
        let requested = &info["transcriptionTimeout"];
        let base = requested["baseSeconds"]
            .as_u64()
            .map_or(self.transcribe_base, Duration::from_secs);
        let per_audio = requested["audioFactor"]
            .as_u64()
            .map_or(self.transcribe_per_audio, |f| f.min(1_000) as u32);
        Limits {
            transcribe_base: base.clamp(self.transcribe_base, MOST_TRANSCRIBE_BASE),
            transcribe_per_audio: per_audio
                .clamp(self.transcribe_per_audio, MOST_TRANSCRIBE_PER_AUDIO),
            ..self
        }
    }

    /// The time for `transcription.begin`, the audio and `transcription.end` together.
    fn transcription(&self, samples: usize) -> Duration {
        let audio = Duration::from_millis(samples as u64 * 1000 / SAMPLE_RATE);
        self.transcribe_base + audio * self.transcribe_per_audio
    }
}

/// Sample rate of the PCM frames the protocol carries.
const SAMPLE_RATE: u64 = 16_000;

/// The longest transcription limits a plugin may ask for.
const MOST_TRANSCRIBE_BASE: Duration = Duration::from_secs(600);
const MOST_TRANSCRIBE_PER_AUDIO: u32 = 10;

/// How long the plugin has before the host gives up on it.
#[derive(Debug, Clone, Copy)]
enum Limit {
    /// Until the response, however many notifications arrive.
    Total(Duration),
    /// Without any message from the plugin, so a long download stays alive while
    /// it reports progress.
    Silence(Duration),
}

impl Limit {
    fn duration(self) -> Duration {
        match self {
            Limit::Total(d) | Limit::Silence(d) => d,
        }
    }
}

/// A running plugin. Calls block, so use it from a worker thread.
pub struct PluginProcess {
    /// `None` once the plugin is reaped, so that the watchdog, which may be
    /// waiting for the lock then, finds nothing to kill.
    child: Arc<Mutex<Option<Child>>>,
    input: BufWriter<ChildStdin>,
    output: BufReader<ChildStdout>,
    next_id: u64,
    limits: Limits,
    watchdog: Watchdog,
    /// The `capabilities` the plugin returned from `initialize`.
    capabilities: Vec<String>,
    /// What the plugin said in `initialize` about spoken languages.
    spoken_languages: SpokenLanguages,
}

impl PluginProcess {
    /// Starts the plugin and performs `initialize`. Returns the process and the
    /// plugin's answer (capabilities, models).
    pub fn start(
        plugin: &InstalledPlugin,
        data_dir: &Path,
        host_version: &str,
    ) -> Result<(Self, Value), PluginError> {
        Self::start_with(plugin, data_dir, host_version, Limits::DEFAULT)
    }

    fn start_with(
        plugin: &InstalledPlugin,
        data_dir: &Path,
        host_version: &str,
        limits: Limits,
    ) -> Result<(Self, Value), PluginError> {
        // Its models and files are the user's alone.
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(data_dir)?;
        // A relative program path would be resolved after the change of directory.
        let executable = std::path::absolute(plugin.executable())?;
        let mut command = Command::new(executable);
        command
            .current_dir(&plugin.dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            // Its own group, so that stopping it reaches every process it
            // started; see `kill_group`.
            .process_group(0);
        // In its own group, the plugin is in the background of a terminal
        // the app runs in, and with `stty tostop` its first line to stderr
        // would stop it with SIGTTOU until the watchdog kills it. Ignored,
        // the signal stays ignored across exec, and the write goes through.
        // SAFETY: signal() is async-signal-safe, and the closure allocates
        // nothing.
        unsafe {
            command.pre_exec(|| {
                if libc::signal(libc::SIGTTOU, libc::SIG_IGN) == libc::SIG_ERR {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = command.spawn()?;
        let input = BufWriter::new(child.stdin.take().expect("piped stdin"));
        let output = BufReader::new(child.stdout.take().expect("piped stdout"));
        let child = Arc::new(Mutex::new(Some(child)));
        let watchdog = Watchdog::start(Arc::clone(&child))?;
        let mut process = Self {
            child,
            input,
            output,
            next_id: 0,
            limits,
            watchdog,
            capabilities: Vec::new(),
            spoken_languages: SpokenLanguages::default(),
        };
        let info = process.call(
            "initialize",
            json!({"protocolVersion": PROTOCOL_VERSION, "hostVersion": host_version, "dataDir": data_dir}),
            &mut |_, _| {},
        )?;
        process.limits = limits.with_plugin_request(&info);
        process.capabilities = info["capabilities"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        process.spoken_languages = SpokenLanguages::from_json(&info);
        Ok((process, info))
    }

    /// What the plugin does with spoken languages, as it said in `initialize`.
    /// Its models may narrow it, see [`SpokenLanguages::for_model`].
    pub fn spoken_languages(&self) -> &SpokenLanguages {
        &self.spoken_languages
    }

    /// True when the plugin takes [`PluginSettings`].
    pub fn takes_settings(&self) -> bool {
        self.capabilities.iter().any(|c| c == CAPABILITY_SETTINGS)
    }

    /// Gives the plugin its settings, replacing the ones it had. Returns the
    /// plugin's answer, or `Null` without asking a plugin that takes no settings.
    pub fn configure(&mut self, settings: &PluginSettings) -> Result<Value, PluginError> {
        if !self.takes_settings() {
            return Ok(Value::Null);
        }
        let params = serde_json::to_value(settings).map_err(io::Error::from)?;
        self.call(SETTINGS_UPDATE, params, &mut |_, _| {})
    }

    /// Sends a request and waits for its response. Notifications that arrive in
    /// between (for example download progress) go to `on_notification`.
    ///
    /// A plugin that does not answer in time is stopped, and the call returns
    /// [`PluginError::TimedOut`]. The process cannot be used after that.
    pub fn call(
        &mut self,
        method: &str,
        params: Value,
        on_notification: &mut dyn FnMut(&str, &Value),
    ) -> Result<Value, PluginError> {
        let limit = self.limits.of(method);
        self.within(method, limit, |process| {
            process.request(method, params, limit, on_notification)
        })
    }

    /// Like [`Self::call`], with a limit the caller sets, for requests whose
    /// time depends on a setting, such as a language model's request timeout.
    pub fn call_with_limit(
        &mut self,
        method: &str,
        params: Value,
        limit: Duration,
        on_notification: &mut dyn FnMut(&str, &Value),
    ) -> Result<Value, PluginError> {
        let limit = Limit::Total(limit);
        self.within(method, limit, |process| {
            process.request(method, params, limit, on_notification)
        })
    }

    /// Transcribes 16 kHz mono audio with the loaded model.
    pub fn transcribe(
        &mut self,
        samples: &[f32],
        language: Option<&str>,
    ) -> Result<Value, PluginError> {
        let options = TranscriptionOptions {
            language: language.map(str::to_owned),
            ..TranscriptionOptions::default()
        };
        self.transcribe_with(samples, &options)
    }

    /// Transcribes like [`Self::transcribe`] with the spoken language, the
    /// language hints, the translation and the prompt in `options`. The caller
    /// gives a plugin only those it said it takes.
    pub fn transcribe_with(
        &mut self,
        samples: &[f32],
        options: &TranscriptionOptions,
    ) -> Result<Value, PluginError> {
        let limit = Limit::Total(self.limits.transcription(samples.len()));
        let mut begin = serde_json::to_value(options).map_err(io::Error::from)?;
        begin["requestId"] = json!("dictation");
        self.within("transcription", limit, |process| {
            process.request("transcription.begin", begin, limit, &mut |_, _| {})?;
            for chunk in samples.chunks(1600) {
                write_frame(&mut process.input, &Frame::Pcm(chunk.to_vec()))?;
            }
            process.request(
                "transcription.end",
                json!({"requestId": "dictation"}),
                limit,
                &mut |_, _| {},
            )
        })
    }

    /// Runs `work` under the watchdog. If the limit runs out, the watchdog kills
    /// the plugin, which ends any read or write that `work` is blocked in.
    fn within<T>(
        &mut self,
        what: &str,
        limit: Limit,
        work: impl FnOnce(&mut Self) -> Result<T, PluginError>,
    ) -> Result<T, PluginError> {
        self.watchdog.arm(limit.duration());
        let result = work(self);
        self.watchdog.disarm();
        if self.watchdog.fired() {
            return Err(PluginError::TimedOut(what.to_owned()));
        }
        result
    }

    fn request(
        &mut self,
        method: &str,
        params: Value,
        limit: Limit,
        on_notification: &mut dyn FnMut(&str, &Value),
    ) -> Result<Value, PluginError> {
        self.next_id += 1;
        let id = self.next_id;
        write_frame(
            &mut self.input,
            &Frame::Json(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})),
        )?;
        loop {
            match read_frame(&mut self.output)? {
                None => {
                    return Err(PluginError::Protocol(format!(
                        "plugin exited during {method}"
                    )));
                }
                Some(Frame::Pcm(_)) => {
                    return Err(PluginError::Protocol("unexpected audio from plugin".into()));
                }
                Some(Frame::Json(message)) => {
                    if message.get("id").and_then(Value::as_u64) == Some(id) {
                        if let Some(error) = message.get("error") {
                            return Err(PluginError::Plugin {
                                code: error["code"].as_i64().unwrap_or(0),
                                message: error["message"]
                                    .as_str()
                                    .unwrap_or("plugin error")
                                    .to_owned(),
                                kind: error["data"]["kind"].as_str().map(str::to_owned),
                                detail: error["data"]["detail"].as_str().map(str::to_owned),
                            });
                        }
                        return Ok(message.get("result").cloned().unwrap_or(Value::Null));
                    }
                    if let Some(name) = message.get("method").and_then(Value::as_str) {
                        if let Limit::Silence(silence) = limit {
                            self.watchdog.arm(silence);
                        }
                        on_notification(name, message.get("params").unwrap_or(&Value::Null));
                    }
                }
            }
        }
    }
}

/// How long the plugin gets to exit after `shutdown`.
const SHUTDOWN_GRACE: Duration = Duration::from_millis(500);

impl Drop for PluginProcess {
    fn drop(&mut self) {
        // A plugin that no longer reads its input would block this write; the
        // watchdog ends it.
        self.watchdog.arm(SHUTDOWN_GRACE);
        let _ = write_frame(
            &mut self.input,
            &Frame::Json(json!({"jsonrpc": "2.0", "id": 0, "method": "shutdown"})),
        );
        // Give the plugin a moment to exit on its own, then make sure it and
        // any helper it started are gone. The plugin is only reaped at the
        // end, so its ID cannot be reused while the group is signalled. It
        // is taken out first: the watchdog may fire during the wait and then
        // wait for the lock, and must not signal the group once it is reaped.
        let Some(mut child) = lock(&self.child).take() else {
            return;
        };
        for _ in 0..20 {
            if has_exited(&child) {
                break;
            }
            std::thread::sleep(SHUTDOWN_GRACE / 20);
        }
        kill_group(&mut child);
        let _ = child.wait();
    }
}

/// True when the plugin has exited, without reaping it.
fn has_exited(child: &Child) -> bool {
    let options = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
    // An error means it was reaped already.
    !matches!(
        rustix::process::waitid(WaitId::Pid(Pid::from_child(child)), options),
        Ok(None)
    )
}

/// Kills the plugin's process group, which holds the plugin and every process
/// it started that did not leave the group. Killing only the plugin would
/// leave its pipes open in a child of a wrapper script, so a blocked read
/// would not return.
///
/// Call it only before the plugin is reaped: until then its ID, which is the
/// group's ID, cannot belong to anything else. Whoever reaps it takes it out of
/// [`PluginProcess::child`] first.
fn kill_group(child: &mut Child) {
    let group = Pid::from_child(child);
    // Signalling group 1 would signal every process the user owns.
    if group != Pid::INIT {
        let _ = rustix::process::kill_process_group(group, Signal::KILL);
    }
    // The plugin itself, should the group be gone.
    let _ = child.kill();
}

/// One thread per plugin process that kills the plugin when a deadline passes.
/// Calls move the deadline; the thread sleeps until it is due.
struct Watchdog {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<WatchState>,
    changed: Condvar,
}

#[derive(Default)]
struct WatchState {
    deadline: Option<Instant>,
    /// The watchdog killed the plugin. It stays set, as the process is gone.
    fired: bool,
    stop: bool,
}

impl Watchdog {
    fn start(child: Arc<Mutex<Option<Child>>>) -> io::Result<Self> {
        let shared = Arc::new(Shared::default());
        let thread = std::thread::Builder::new()
            .name("plugin-watchdog".into())
            .spawn({
                let shared = Arc::clone(&shared);
                move || watch(&shared, &child)
            })?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    /// Kills the plugin unless `disarm` or another `arm` comes within `limit`.
    fn arm(&self, limit: Duration) {
        lock(&self.shared.state).deadline = Some(Instant::now() + limit);
        self.shared.changed.notify_one();
    }

    fn disarm(&self) {
        lock(&self.shared.state).deadline = None;
    }

    fn fired(&self) -> bool {
        lock(&self.shared.state).fired
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        lock(&self.shared.state).stop = true;
        self.shared.changed.notify_one();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn watch(shared: &Shared, child: &Mutex<Option<Child>>) {
    let mut state = lock(&shared.state);
    while !state.stop {
        let Some(deadline) = state.deadline else {
            state = shared
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
            continue;
        };
        let now = Instant::now();
        if now < deadline {
            state = shared
                .changed
                .wait_timeout(state, deadline - now)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
            continue;
        }
        state.deadline = None;
        state.fired = true;
        drop(state);
        // The pipes close once every process that holds them is gone, so the
        // blocked read or write returns. A plugin that is reaped already is
        // gone, and its ID may be another's.
        if let Some(child) = lock(child).as_mut() {
            kill_group(child);
        }
        state = lock(&shared.state);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The app version the tests discover with.
    const HOST: &str = "0.1.0";

    fn manifest(version: &str, executable: &str) -> Value {
        json!({
            "id": "com.typewhisper.example", "name": "Example", "version": version, "protocolVersion": 1,
            "minHostVersion": "0.1.0", "executable": executable, "categories": ["transcription"],
            "locality": "local", "architectures": [host_architecture()]
        })
    }

    fn write_manifest(root: &Path, folder: &str, manifest: &Value) {
        let dir = root.join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
    }

    fn write_plugin(root: &Path, folder: &str, version: &str, executable: &str) {
        write_manifest(root, folder, &manifest(version, executable));
    }

    /// A plugin with `changes` made to the usual manifest.
    fn write_changed(root: &Path, folder: &str, version: &str, changes: Value) {
        let mut manifest = manifest(version, "bin/example");
        for (key, value) in changes.as_object().unwrap() {
            manifest[key] = value.clone();
        }
        write_manifest(root, folder, &manifest);
    }

    fn temp_root(name: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("tw-plugin-host-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        root
    }

    #[test]
    fn highest_version_wins_and_system_wins_ties() {
        let root = temp_root("versions");
        let (user, system) = (root.join("user"), root.join("system"));
        write_plugin(&user, "a", "1.10.0", "bin/example");
        write_plugin(&system, "a", "1.9.3", "bin/example");
        let found = discover(&[(user.clone(), false), (system.clone(), true)], HOST).plugins;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].manifest.version, "1.10.0");

        write_plugin(&system, "a", "1.10.0", "bin/example");
        let found = discover(&[(user, false), (system, true)], HOST).plugins;
        assert!(found[0].is_system);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn rejects_executables_outside_the_plugin_folder() {
        let root = temp_root("paths");
        write_plugin(&root, "a", "1.0.0", "../../bin/sh");
        write_plugin(&root, "b", "1.0.0", "/bin/sh");
        let found = discover(&[(root.clone(), false)], HOST);
        assert!(found.plugins.is_empty());
        assert_eq!(found.skipped.len(), 2);
        assert!(
            found.skipped.iter().all(
                |s| matches!(&s.reason, SkipReason::InvalidManifest(d) if d.contains("outside"))
            )
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_copy_that_cannot_run_does_not_hide_one_that_can() {
        let root = temp_root("compatible");
        let (user, system) = (root.join("user"), root.join("system"));
        let dirs = [(user.clone(), false), (system.clone(), true)];
        write_plugin(&system, "a", "0.1.0", "bin/example");
        let check = |changes: Value| {
            write_changed(&user, "a", "9.0.0", changes);
            let found = discover(&dirs, HOST);
            assert_eq!(found.plugins.len(), 1);
            assert_eq!(found.plugins[0].manifest.version, "0.1.0");
            assert_eq!(found.skipped.len(), 1);
            assert_eq!(found.skipped[0].dir, user.join("a"));
            assert_eq!(found.skipped[0].version.as_deref(), Some("9.0.0"));
            // The working copy stands in, so there is nothing to show.
            assert!(found.cannot_run().is_empty());
            found.skipped[0].reason.clone()
        };
        assert_eq!(
            check(json!({"minHostVersion": "99.0"})),
            SkipReason::NeedsNewerApp {
                required: "99.0".into()
            }
        );
        assert_eq!(
            check(json!({"architectures": ["riscv-none"]})),
            SkipReason::OtherArchitecture {
                host: host_architecture().into()
            }
        );
        assert!(matches!(
            check(json!({"architectures": []})),
            SkipReason::OtherArchitecture { .. }
        ));
        assert!(matches!(
            check(json!({"protocolVersion": 2})),
            SkipReason::InvalidManifest(d) if d.contains("protocol 2")
        ));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn reports_plugins_without_a_usable_copy() {
        let root = temp_root("cannot-run");
        let (user, system) = (root.join("user"), root.join("system"));
        let dirs = [(user.clone(), false), (system.clone(), true)];
        write_changed(&user, "a", "1.0.0", json!({"minHostVersion": "2.0"}));
        write_changed(&system, "a", "1.1.0", json!({"minHostVersion": "3.0"}));
        // Not a plugin: no manifest.
        std::fs::create_dir_all(system.join("share")).unwrap();
        // Broken manifests are named by their folder; one in a system folder
        // is only logged.
        write_manifest(&user, "broken", &json!({"name": 3}));
        write_manifest(&system, "broken-system", &json!({}));

        let found = discover(&dirs, "1.5.0");
        assert!(found.plugins.is_empty());
        assert_eq!(found.skipped.len(), 4);
        let shown = found.cannot_run();
        assert_eq!(shown.len(), 2);
        // The newest copy of the plugin, in the place of the first.
        assert_eq!(shown[0].title(), "Example");
        assert_eq!(
            shown[0].reason,
            SkipReason::NeedsNewerApp {
                required: "3.0".into()
            }
        );
        assert_eq!(shown[1].title(), "broken");
        assert!(matches!(shown[1].reason, SkipReason::InvalidManifest(_)));
        // A speech engine, and a manifest that says nothing readable.
        assert!(shown[0].may_transcribe() && shown[1].may_transcribe());
        let line = shown[0].to_string();
        assert!(
            line.contains("com.typewhisper.example") && line.contains("3.0"),
            "{line}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_plugin_of_another_kind_that_cannot_run_is_no_engine() {
        let root = temp_root("categories");
        let changes = json!({"minHostVersion": "99.0", "categories": ["llm"]});
        write_changed(&root, "a", "1.0.0", changes);
        let found = discover(&[(root.clone(), false)], HOST);
        let shown = found.cannot_run();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].categories, ["llm"]);
        assert!(!shown[0].may_transcribe());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn rejects_plugin_ids_that_are_no_folder_names() {
        let root = temp_root("ids");
        for (folder, id) in [
            ("a", "../../escape"),
            ("b", "/home"),
            ("c", ".."),
            ("d", ""),
        ] {
            write_changed(&root, folder, "1.0.0", json!({"id": id}));
        }
        let found = discover(&[(root.clone(), false)], HOST);
        assert!(found.plugins.is_empty());
        assert_eq!(found.skipped.len(), 4);
        assert!(
            found
                .skipped
                .iter()
                .all(|s| matches!(&s.reason, SkipReason::InvalidManifest(d) if d.contains("ID")))
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn names_architectures_as_the_plugin_catalog_does() {
        assert_eq!(architecture_name("x86_64"), "x64");
        assert_eq!(architecture_name("aarch64"), "arm64");
        assert_eq!(architecture_name("riscv64"), "riscv64");
        let root = temp_root("arch");
        write_changed(
            &root,
            "a",
            "1.0.0",
            json!({"architectures": ["X64", "ARM64"]}),
        );
        assert_eq!(
            discover_for(&[(root.clone(), false)], HOST, "x64")
                .plugins
                .len(),
            1
        );
        assert_eq!(
            discover_for(&[(root.clone(), false)], HOST, "arm64")
                .plugins
                .len(),
            1
        );
        let other = discover_for(&[(root.clone(), false)], HOST, "riscv64");
        assert!(other.plugins.is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn finds_plugins_inside_flatpak_extensions() {
        let root = temp_root("extensions");
        let extension = root.join("Parakeet");
        write_plugin(
            &extension,
            "com.typewhisper.example",
            "1.0.0",
            "bin/example",
        );
        // flatpak-builder's own manifest at the extension root is no plugin.
        std::fs::write(extension.join("manifest.json"), r#"{"id": "x"}"#).unwrap();
        std::fs::write(root.join("stray-file"), "").unwrap();

        let roots = subfolders(&root);
        assert_eq!(roots, std::slice::from_ref(&extension));
        let found = discover(&[(extension, true)], HOST);
        assert!(found.skipped.is_empty(), "{:?}", found.skipped);
        let found = found.plugins;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].manifest.id, "com.typewhisper.example");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn compares_versions_numerically() {
        assert_eq!(compare_versions("1.10.0", "1.9.9"), Ordering::Greater);
        assert_eq!(compare_versions("1.2", "1.2.0"), Ordering::Equal);
        // Pre-releases come before their release, and in order.
        assert_eq!(compare_versions("1.0.0-beta.2", "1.0.0"), Ordering::Less);
        assert_eq!(compare_versions("1.0.0-beta.2", "0.9.0"), Ordering::Greater);
        assert_eq!(
            compare_versions("1.0.0-beta.10", "1.0.0-beta.2"),
            Ordering::Greater
        );
        assert_eq!(
            compare_versions("1.0.0-alpha", "1.0.0-beta"),
            Ordering::Less
        );
        assert_eq!(
            compare_versions("1.0.0-alpha", "1.0.0-alpha.1"),
            Ordering::Less
        );
        assert_eq!(compare_versions("1.0.0-1", "1.0.0-alpha"), Ordering::Less);
        assert_eq!(compare_versions("1.0.0+build.5", "1.0.0"), Ordering::Equal);
    }

    /// Short limits for the fake plugins. `quick` still leaves them time to start
    /// on a busy machine.
    const FAST: Limits = Limits {
        quick: Duration::from_secs(2),
        load_model: Duration::from_millis(300),
        download_silence: Duration::from_secs(1),
        transcribe_base: Duration::from_millis(300),
        transcribe_per_audio: 0,
    };

    /// Longer than any test waits, so a plugin still sleeping proves that the
    /// watchdog ended it.
    const HANG: &str = "exec sleep 30";

    fn frame(message: Value) -> Vec<u8> {
        let mut bytes = Vec::new();
        write_frame(&mut bytes, &Frame::Json(message)).unwrap();
        bytes
    }

    fn response(id: u64, result: Value) -> Vec<u8> {
        frame(json!({"jsonrpc": "2.0", "id": id, "result": result}))
    }

    /// A plugin made of a shell script. It runs in its own folder, where it can
    /// `cat` the given frames to answer requests.
    fn fake_plugin(root: &Path, script: &str, frames: &[(&str, Vec<u8>)]) -> InstalledPlugin {
        use std::os::unix::fs::PermissionsExt;
        write_plugin(root, "fake", "1.0.0", "plugin");
        let dir = root.join("fake");
        for (name, bytes) in frames {
            std::fs::write(dir.join(name), bytes).unwrap();
        }
        let executable = dir.join("plugin");
        std::fs::write(&executable, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755)).unwrap();
        discover(&[(root.to_path_buf(), false)], HOST)
            .plugins
            .remove(0)
    }

    /// Starts a fake plugin. While one test writes its script, another may be
    /// starting a process that briefly inherits the open file, and exec then
    /// fails with "Text file busy". Trying again a moment later works.
    fn start_fake(
        plugin: &InstalledPlugin,
        root: &Path,
        limits: Limits,
    ) -> Result<(PluginProcess, Value), PluginError> {
        for _ in 0..50 {
            match PluginProcess::start_with(plugin, &root.join("data"), "0.1.0", limits) {
                Err(PluginError::Io(e)) if e.kind() == io::ErrorKind::ExecutableFileBusy => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                started => return started,
            }
        }
        panic!("the fake plugin stayed busy");
    }

    fn killed(process: &PluginProcess) -> bool {
        use std::os::unix::process::ExitStatusExt;
        // Taken out, so that dropping the process does not signal its group.
        let child = lock(&process.child).take();
        child.unwrap().wait().unwrap().signal() == Some(9)
    }

    #[test]
    fn leaves_an_answering_plugin_alone() {
        let root = temp_root("answering");
        let plugin = fake_plugin(
            &root,
            // The download takes longer than its silence limit but reports progress
            // in between.
            "cat initialize.frame\n\
             for i in 1 2 3 4 5 6; do sleep 0.3; cat progress.frame; done\n\
             cat download.frame begin.frame end.frame\n\
             exec cat > /dev/null",
            &[
                ("initialize.frame", response(1, json!({"models": []}))),
                (
                    "progress.frame",
                    frame(json!({"jsonrpc": "2.0", "method": "models.progress"})),
                ),
                ("download.frame", response(2, json!({"installed": true}))),
                ("begin.frame", response(3, json!({}))),
                ("end.frame", response(4, json!({"text": "hello"}))),
            ],
        );
        let (mut process, _) = start_fake(&plugin, &root, FAST).unwrap();

        let mut progress = 0;
        let started = Instant::now();
        let downloaded = process.call("models.download", json!({}), &mut |method, _| {
            assert_eq!(method, "models.progress");
            progress += 1;
        });
        assert_eq!(downloaded.unwrap(), json!({"installed": true}));
        assert_eq!(progress, 6);
        assert!(started.elapsed() > FAST.download_silence);

        let transcribed = process.transcribe(&[0.0; 16_000], None).unwrap();
        assert_eq!(transcribed["text"], "hello");
        assert!(!has_exited(lock(&process.child).as_ref().unwrap()));
        drop(process);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn only_the_user_can_read_the_plugins_data() {
        use std::os::unix::fs::PermissionsExt;
        let root = temp_root("data-mode");
        let plugin = fake_plugin(
            &root,
            "cat initialize.frame\nexec cat > /dev/null",
            &[("initialize.frame", response(1, json!({"models": []})))],
        );
        let (process, _) = start_fake(&plugin, &root, FAST).unwrap();
        let mode = std::fs::metadata(root.join("data"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o700);
        drop(process);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn stops_a_plugin_that_does_not_answer() {
        let root = temp_root("silent");
        let plugin = fake_plugin(
            &root,
            &format!("cat initialize.frame\n{HANG}"),
            &[("initialize.frame", response(1, json!({})))],
        );
        let (mut process, _) = start_fake(&plugin, &root, FAST).unwrap();

        let started = Instant::now();
        let loaded = process.call("transcription.loadModel", json!({}), &mut |_, _| {});
        assert!(matches!(loaded, Err(PluginError::TimedOut(m)) if m == "transcription.loadModel"));
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(killed(&process));
        drop(process);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_call_with_its_own_limit_waits_that_long() {
        let root = temp_root("own-limit");
        // The answer comes after the quick limit, but within the caller's.
        let plugin = fake_plugin(
            &root,
            &format!("cat initialize.frame\nsleep 2.5\ncat answer.frame\n{HANG}"),
            &[
                ("initialize.frame", response(1, json!({}))),
                ("answer.frame", response(2, json!({"text": "done"}))),
            ],
        );
        let (mut process, _) = start_fake(&plugin, &root, FAST).unwrap();
        let answered = process.call_with_limit(
            "llm.process",
            json!({}),
            Duration::from_secs(8),
            &mut |_, _| {},
        );
        assert_eq!(answered.unwrap(), json!({"text": "done"}));

        let stopped = process.call_with_limit(
            "llm.process",
            json!({}),
            Duration::from_millis(300),
            &mut |_, _| {},
        );
        assert!(
            matches!(&stopped, Err(PluginError::TimedOut(m)) if m == "llm.process"),
            "{stopped:?}"
        );
        drop(process);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn stops_a_plugin_that_hangs_on_start() {
        let root = temp_root("hanging-start");
        let plugin = fake_plugin(&root, &format!("echo $$ > pid\n{HANG}"), &[]);
        let limits = Limits {
            quick: Duration::from_millis(500),
            ..FAST
        };

        let started = Instant::now();
        let result = start_fake(&plugin, &root, limits);
        assert!(matches!(result, Err(PluginError::TimedOut(m)) if m == "initialize"));
        assert!(started.elapsed() < Duration::from_secs(10));
        let pid = std::fs::read_to_string(plugin.dir.join("pid")).unwrap();
        assert!(!Path::new("/proc").join(pid.trim()).exists());
        let _ = std::fs::remove_dir_all(root);
    }

    /// True when the process is gone or only waits to be reaped.
    fn ended(pid: &str) -> bool {
        let stat = std::fs::read_to_string(Path::new("/proc").join(pid.trim()).join("stat"));
        // The state follows the command name in parentheses.
        stat.map_or(true, |stat| {
            stat.rsplit_once(") ")
                .is_some_and(|(_, rest)| rest.starts_with('Z'))
        })
    }

    #[test]
    fn stops_a_wrapper_whose_child_keeps_the_output() {
        let root = temp_root("wrapper");
        // Without `exec`, and with a command after it, the shell forks `sleep`,
        // which keeps the output open after the shell is killed.
        let plugin = fake_plugin(&root, "sleep 30 &\necho $! > helper\nwait\nexit 0", &[]);
        let limits = Limits {
            quick: Duration::from_millis(500),
            ..FAST
        };

        let started = Instant::now();
        let result = start_fake(&plugin, &root, limits);
        assert!(matches!(result, Err(PluginError::TimedOut(m)) if m == "initialize"));
        assert!(started.elapsed() < Duration::from_secs(10));
        let helper = std::fs::read_to_string(plugin.dir.join("helper")).unwrap();
        assert!(ended(&helper));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn ends_the_plugins_helpers_on_drop() {
        let root = temp_root("helpers");
        let plugin = fake_plugin(
            &root,
            // The helper does not hold the pipes, so only the group kill ends it.
            "sleep 30 </dev/null >/dev/null &\necho $! > helper\n\
             cat initialize.frame\nexec cat > /dev/null",
            &[("initialize.frame", response(1, json!({})))],
        );
        let (process, _) = start_fake(&plugin, &root, FAST).unwrap();
        let helper = std::fs::read_to_string(plugin.dir.join("helper")).unwrap();
        assert!(!ended(&helper));
        drop(process);
        let deadline = Instant::now() + Duration::from_secs(2);
        while !ended(&helper) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(ended(&helper));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_plugin_ignores_sigttou() {
        let root = temp_root("sigttou");
        let plugin = fake_plugin(
            &root,
            "grep SigIgn /proc/$$/status > ignored\n\
             cat initialize.frame\nexec cat > /dev/null",
            &[("initialize.frame", response(1, json!({})))],
        );
        let (process, _) = start_fake(&plugin, &root, FAST).unwrap();
        let line = std::fs::read_to_string(plugin.dir.join("ignored")).unwrap();
        let mask =
            u64::from_str_radix(line.trim().trim_start_matches("SigIgn:").trim(), 16).unwrap();
        assert_ne!(mask & (1 << (libc::SIGTTOU - 1)), 0, "{line}");
        drop(process);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn stops_a_plugin_that_stops_reading_audio() {
        let root = temp_root("deaf");
        let plugin = fake_plugin(
            &root,
            &format!("cat initialize.frame begin.frame\n{HANG}"),
            &[
                ("initialize.frame", response(1, json!({}))),
                ("begin.frame", response(2, json!({}))),
            ],
        );
        let (mut process, _) = start_fake(&plugin, &root, FAST).unwrap();

        // Five seconds of audio overfill the pipe, so the host blocks while writing it.
        let started = Instant::now();
        let transcribed = process.transcribe(&[0.0; 5 * 16_000], None);
        assert!(matches!(transcribed, Err(PluginError::TimedOut(m)) if m == "transcription"));
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(killed(&process));
        drop(process);
        let _ = std::fs::remove_dir_all(root);
    }

    /// The frames the host wrote to a fake plugin that saved its input to `input`.
    fn requests(plugin: &InstalledPlugin) -> Vec<Value> {
        let bytes = std::fs::read(plugin.dir.join("input")).unwrap();
        let mut reader = bytes.as_slice();
        let mut found = Vec::new();
        while let Ok(Some(frame)) = read_frame(&mut reader) {
            if let Frame::Json(message) = frame {
                found.push(message);
            }
        }
        found
    }

    #[test]
    fn gives_settings_only_to_a_plugin_that_takes_them() {
        let root = temp_root("settings");
        let plugin = fake_plugin(
            &root,
            "cat initialize.frame settings.frame failure.frame\nexec cat > input",
            &[
                (
                    "initialize.frame",
                    response(1, json!({"capabilities": ["transcription", "settings"]})),
                ),
                ("settings.frame", response(2, json!({"configured": true}))),
                (
                    "failure.frame",
                    frame(json!({"jsonrpc": "2.0", "id": 3, "error": {
                        "code": -32020, "message": "Invalid API key",
                        "data": {"kind": "authentication"}
                    }})),
                ),
            ],
        );
        let (mut process, _) = start_fake(&plugin, &root, FAST).unwrap();
        assert!(process.takes_settings());
        let settings: PluginSettings = serde_json::from_value(json!({
            "values": {"selectedModel": "whisper-large-v3"}, "secrets": {"api-key": "gsk_test"}
        }))
        .unwrap();
        assert_eq!(
            process.configure(&settings).unwrap(),
            json!({"configured": true})
        );
        let options = TranscriptionOptions {
            language: Some("de".into()),
            prompt: Some("TypeWhisper".into()),
            ..TranscriptionOptions::default()
        };
        let failed = process.transcribe_with(&[0.0; 1600], &options);
        assert!(matches!(
            failed,
            Err(PluginError::Plugin { code: -32020, kind: Some(k), .. }) if k == "authentication"
        ));
        drop(process);

        let sent = requests(&plugin);
        assert_eq!(sent[1]["method"], SETTINGS_UPDATE);
        assert_eq!(sent[1]["params"]["secrets"]["api-key"], "gsk_test");
        assert_eq!(
            sent[1]["params"]["values"]["selectedModel"],
            "whisper-large-v3"
        );
        assert_eq!(sent[2]["method"], "transcription.begin");
        assert_eq!(sent[2]["params"]["language"], "de");
        assert_eq!(sent[2]["params"]["prompt"], "TypeWhisper");
        assert_eq!(sent[2]["params"]["requestId"], "dictation");
        // Nothing the plugin did not ask for.
        assert!(sent[2]["params"].get("languageHints").is_none());
        assert!(sent[2]["params"].get("translate").is_none());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn sends_language_hints_and_translation() {
        let root = temp_root("hints");
        let plugin = fake_plugin(
            &root,
            "cat initialize.frame begin.frame end.frame\nexec cat > input",
            &[
                (
                    "initialize.frame",
                    response(
                        1,
                        json!({"supportedLanguages": ["de", "en"], "acceptsLanguageHints": true}),
                    ),
                ),
                ("begin.frame", response(2, json!({}))),
                ("end.frame", response(3, json!({"text": "Hello"}))),
            ],
        );
        let (mut process, _) = start_fake(&plugin, &root, FAST).unwrap();
        let languages = process.spoken_languages();
        assert!(languages.accepts_language_hints && !languages.supports_translation);
        assert_eq!(
            languages.supported_languages.as_deref(),
            Some(&["de".to_owned(), "en".to_owned()][..])
        );
        let options = TranscriptionOptions {
            language_hints: vec!["de".into(), "en".into()],
            translate: true,
            ..TranscriptionOptions::default()
        };
        let transcribed = process.transcribe_with(&[0.0; 1600], &options).unwrap();
        assert_eq!(transcribed["text"], "Hello");
        drop(process);

        let begin = &requests(&plugin)[1];
        assert_eq!(begin["method"], "transcription.begin");
        assert_eq!(
            begin["params"],
            json!({"requestId": "dictation", "language": null,
                   "languageHints": ["de", "en"], "translate": true})
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn keeps_settings_from_a_plugin_without_the_capability() {
        let root = temp_root("no-settings");
        let plugin = fake_plugin(
            &root,
            "cat initialize.frame\nexec cat > input",
            &[(
                "initialize.frame",
                response(1, json!({"capabilities": ["transcription"]})),
            )],
        );
        let (mut process, _) = start_fake(&plugin, &root, FAST).unwrap();
        assert!(!process.takes_settings());
        let mut settings = PluginSettings::default();
        settings.secrets.insert("api-key".into(), "gsk_test".into());
        assert_eq!(process.configure(&settings).unwrap(), Value::Null);
        drop(process);

        let sent = requests(&plugin);
        assert_eq!(sent[0]["method"], "initialize");
        assert!(sent.iter().all(|m| m["method"] != SETTINGS_UPDATE));
        let bytes = std::fs::read(plugin.dir.join("input")).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("gsk_test"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn gives_transcription_time_for_its_audio() {
        let minute = 60 * SAMPLE_RATE as usize;
        assert_eq!(
            Limits::DEFAULT.transcription(minute),
            Duration::from_secs(90)
        );
    }

    #[test]
    fn gives_a_slow_plugin_the_time_it_asks_for_within_bounds() {
        let minute = 60 * SAMPLE_RATE as usize;
        let ask = |base: u64, factor: u64| {
            Limits::DEFAULT
                .with_plugin_request(
                    &json!({"transcriptionTimeout": {"baseSeconds": base, "audioFactor": factor}}),
                )
                .transcription(minute)
        };
        assert_eq!(ask(180, 3), Duration::from_secs(180 + 3 * 60));
        // Never shorter than the default, never longer than the cap.
        assert_eq!(ask(1, 0), Duration::from_secs(90));
        assert_eq!(ask(1_000_000, 1_000), Duration::from_secs(600 + 10 * 60));
        let unchanged = Limits::DEFAULT.with_plugin_request(&json!({"models": []}));
        assert_eq!(unchanged.transcription(minute), Duration::from_secs(90));
        assert_eq!(unchanged.load_model, Limits::DEFAULT.load_model);
    }
}
