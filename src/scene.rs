use crate::ink::{InkCanvas, InkStroke, Point};
use crate::preferences::Preferences;
use crate::spotlight::FocusStop;
use crate::typewriter::{StripSnapshot, TypewriterOverlay, FONT_SIZE_PX};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Reserved board name for automatic session persistence across toggle/restart.
pub const AUTOSAVE_BOARD_NAME: &str = "_last_session";

/// Default maximum number of actions kept in `UndoHistory`.
pub const DEFAULT_MAX_HISTORY: usize = 100;

/// Current serialized schema version for `BoardSnapshot`.
pub const CURRENT_BOARD_VERSION: u32 = 1;

/// Guard against OOM from corrupt or unexpectedly huge board JSON files (32 MiB).
const MAX_BOARD_FILE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_BOARD_STROKES: usize = 2000;
const MAX_POINTS_PER_SAVED_STROKE: usize = 8192;
const MAX_BOARD_STRIPS: usize = 64;
const MAX_STRIP_TEXT_CHARS: usize = 4096;

fn default_board_version() -> u32 {
    CURRENT_BOARD_VERSION
}

fn default_font_size() -> f32 {
    FONT_SIZE_PX
}

fn default_stroke_width() -> f32 {
    4.0
}

fn default_stroke_color() -> [f32; 4] {
    [1.0, 0.2, 0.2, 1.0]
}

fn default_strip_color() -> [f32; 4] {
    [0.4, 0.7, 1.0, 1.0]
}

fn default_true() -> bool {
    true
}

fn sanitize_color(color: [f32; 4], fallback: [f32; 4]) -> [f32; 4] {
    [
        if color[0].is_finite() { color[0].clamp(0.0, 1.0) } else { fallback[0] },
        if color[1].is_finite() { color[1].clamp(0.0, 1.0) } else { fallback[1] },
        if color[2].is_finite() { color[2].clamp(0.0, 1.0) } else { fallback[2] },
        if color[3].is_finite() { color[3].clamp(0.0, 1.0) } else { fallback[3] },
    ]
}

fn sanitize_width(w: f32) -> f32 {
    if w.is_finite() {
        w.clamp(1.0, 200.0)
    } else {
        default_stroke_width()
    }
}

fn sanitize_font_size(sz: f32) -> f32 {
    if sz.is_finite() && sz > 0.0 {
        sz.clamp(8.0, 256.0)
    } else {
        FONT_SIZE_PX
    }
}

fn is_windows_reserved_name(s: &str) -> bool {
    let upper = s.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedStroke {
    #[serde(default)]
    pub points: Vec<[f32; 2]>,
    #[serde(default = "default_stroke_color")]
    pub color: [f32; 4],
    #[serde(default = "default_stroke_width")]
    pub width: f32,
    #[serde(default)]
    pub arrow: bool,
    #[serde(default)]
    pub highlighter: bool,
}

impl From<&InkStroke> for SavedStroke {
    fn from(stroke: &InkStroke) -> Self {
        Self {
            points: stroke
                .points
                .iter()
                .filter(|p| p.x.is_finite() && p.y.is_finite())
                .map(|p| [p.x, p.y])
                .collect(),
            color: sanitize_color(stroke.color, default_stroke_color()),
            width: sanitize_width(stroke.width),
            arrow: stroke.arrow,
            highlighter: stroke.highlighter,
        }
    }
}

impl SavedStroke {
    fn sanitized(&self) -> Self {
        Self {
            points: self
                .points
                .iter()
                .copied()
                .filter(|[x, y]| x.is_finite() && y.is_finite())
                .take(MAX_POINTS_PER_SAVED_STROKE)
                .collect(),
            color: sanitize_color(self.color, default_stroke_color()),
            width: sanitize_width(self.width),
            arrow: self.arrow,
            highlighter: self.highlighter,
        }
    }

    /// Restores a saved stroke as a pinned (non-fading) `InkStroke`.
    pub fn to_ink_stroke(&self) -> InkStroke {
        let clean = self.sanitized();
        InkStroke::from_parts(
            clean.points.iter().map(|&[x, y]| Point::new(x, y)).collect(),
            clean.color,
            clean.width,
            clean.arrow,
            clean.highlighter,
            Some(Instant::now()),
            None,
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedStrip {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub anchor: [f32; 2],
    #[serde(default = "default_font_size")]
    pub font_size: f32,
    #[serde(default = "default_strip_color")]
    pub color: [f32; 4],
    #[serde(default = "default_true")]
    pub pinned: bool,
}

impl From<&StripSnapshot> for SavedStrip {
    fn from(snap: &StripSnapshot) -> Self {
        Self {
            text: snap.text.clone(),
            anchor: [
                if snap.anchor_x.is_finite() { snap.anchor_x } else { 100.0 },
                if snap.anchor_y.is_finite() { snap.anchor_y } else { 100.0 },
            ],
            font_size: sanitize_font_size(snap.font_size),
            color: sanitize_color(snap.accent_color, default_strip_color()),
            pinned: snap.pinned,
        }
    }
}

impl SavedStrip {
    fn sanitized(&self) -> Self {
        let text: String = self.text.chars().take(MAX_STRIP_TEXT_CHARS).collect();
        Self {
            text,
            anchor: [
                if self.anchor[0].is_finite() { self.anchor[0] } else { 100.0 },
                if self.anchor[1].is_finite() { self.anchor[1] } else { 100.0 },
            ],
            font_size: sanitize_font_size(self.font_size),
            color: sanitize_color(self.color, default_strip_color()),
            pinned: self.pinned,
        }
    }

    pub fn to_strip_snapshot(&self) -> StripSnapshot {
        let clean = self.sanitized();
        StripSnapshot {
            text: clean.text,
            anchor_x: clean.anchor[0],
            anchor_y: clean.anchor[1],
            font_size: clean.font_size,
            accent_color: clean.color,
            pinned: clean.pinned,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoardSnapshot {
    #[serde(default = "default_board_version")]
    pub version: u32,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub created_at_unix: u64,
    #[serde(default)]
    pub strokes: Vec<SavedStroke>,
    #[serde(default)]
    pub strips: Vec<SavedStrip>,
    #[serde(default)]
    pub focus_stops: Vec<FocusStop>,
}

impl BoardSnapshot {
    fn sanitized(&self) -> Self {
        Self {
            version: if self.version == 0 {
                CURRENT_BOARD_VERSION
            } else {
                self.version
            },
            name: self.name.clone(),
            created_at_unix: self.created_at_unix,
            strokes: self
                .strokes
                .iter()
                .map(SavedStroke::sanitized)
                .filter(|s| !s.points.is_empty())
                .take(MAX_BOARD_STROKES)
                .collect(),
            strips: self
                .strips
                .iter()
                .map(SavedStrip::sanitized)
                .filter(|s| !s.text.is_empty())
                .take(MAX_BOARD_STRIPS)
                .collect(),
            focus_stops: self
                .focus_stops
                .iter()
                .take(crate::spotlight::MAX_FOCUS_STOPS)
                .map(FocusStop::sanitized)
                .collect(),
        }
    }

    /// Captures all current ink strokes and non-exiting typewriter strips into a `BoardSnapshot`.
    pub fn capture(
        name: impl Into<String>,
        ink: &InkCanvas,
        typewriter: &TypewriterOverlay,
    ) -> Self {
        Self::capture_with_stops(name, ink, typewriter, &[])
    }

    /// Captures ink strokes, typewriter strips, and Spotlight Stage Focus Stops into a `BoardSnapshot`.
    pub fn capture_with_stops(
        name: impl Into<String>,
        ink: &InkCanvas,
        typewriter: &TypewriterOverlay,
        focus_stops: &[FocusStop],
    ) -> Self {
        let strokes = ink
            .strokes
            .iter()
            .map(SavedStroke::from)
            .filter(|s| !s.points.is_empty())
            .collect();
        let strips = typewriter
            .export_strips()
            .iter()
            .map(SavedStrip::from)
            .filter(|s| !s.text.is_empty())
            .collect();
        let stops = focus_stops
            .iter()
            .take(crate::spotlight::MAX_FOCUS_STOPS)
            .map(FocusStop::sanitized)
            .collect();
        Self {
            version: CURRENT_BOARD_VERSION,
            name: name.into(),
            created_at_unix: now_unix_secs(),
            strokes,
            strips,
            focus_stops: stops,
        }
    }

    /// Restores this snapshot onto `ink` and `typewriter`, replacing their current contents.
    /// All restored strokes (`fade_delay = None`, `finished_at = Some(now)`) and strips (`Pinned`)
    /// stay visible indefinitely so a loaded saved board never unexpectedly fades away.
    pub fn apply_to(&self, ink: &mut InkCanvas, typewriter: &mut TypewriterOverlay, now: Instant) {
        ink.clear();
        for saved in &self.strokes {
            if !saved.points.is_empty() {
                let mut stroke = saved.to_ink_stroke();
                stroke.finished_at = Some(now);
                stroke.fade_delay = None;
                ink.push_stroke(stroke);
            }
        }
        let snaps: Vec<StripSnapshot> = self
            .strips
            .iter()
            .map(|s| {
                let mut snap = s.to_strip_snapshot();
                snap.pinned = true;
                snap
            })
            .collect();
        typewriter.import_strips(&snaps, now);
    }

    pub fn is_empty(&self) -> bool {
        self.strokes.is_empty() && self.strips.is_empty() && self.focus_stops.is_empty()
    }
}

/// Lightweight metadata entry returned by `BoardStore::list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardMeta {
    pub name: String,
    pub created_at_unix: u64,
    pub stroke_count: usize,
    pub strip_count: usize,
}

/// Manages saving, loading, listing, and deleting named annotation boards on disk.
#[derive(Debug, Clone)]
pub struct BoardStore {
    dir: PathBuf,
}

impl Default for BoardStore {
    fn default() -> Self {
        Self::new()
    }
}

impl BoardStore {
    pub fn new() -> Self {
        Self::with_dir(Preferences::app_data_dir().join("boards"))
    }

    pub fn with_dir(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Sanitizes an arbitrary board name into a safe cross-platform filename stem.
    /// Preserves Unicode letters/digits, strips path traversal/control characters,
    /// truncates safely at UTF-8 character boundaries (<= 64 bytes), and avoids OS reserved names.
    pub fn sanitize_name(name: &str) -> String {
        let trimmed = name.trim();
        let mut out = String::with_capacity(trimmed.len().min(64));
        let mut prev_underscore = false;
        for ch in trimmed.chars() {
            if ch.is_alphanumeric() || ch == '-' || ch == '_' {
                if out.len() + ch.len_utf8() > 64 {
                    break;
                }
                out.push(ch);
                prev_underscore = ch == '_';
            } else if ch.is_whitespace() && !prev_underscore && !out.is_empty() {
                if out.len() + 1 > 64 {
                    break;
                }
                out.push('_');
                prev_underscore = true;
            }
        }
        let cleaned = out.trim_matches(|c| c == '_' || c == '-');
        if cleaned.is_empty() {
            "board".to_string()
        } else if is_windows_reserved_name(cleaned) {
            format!("board_{cleaned}")
        } else {
            cleaned.to_string()
        }
    }

    fn stem_for(name: &str) -> String {
        if name == AUTOSAVE_BOARD_NAME {
            AUTOSAVE_BOARD_NAME.to_string()
        } else {
            Self::sanitize_name(name)
        }
    }

    fn path_for(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{}.json", Self::stem_for(name)))
    }

    fn backup_path_for(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{}.json.bak", Self::stem_for(name)))
    }

    fn read_bounded_json(path: &Path) -> io::Result<String> {
        let meta = fs::metadata(path)?;
        if !meta.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "board path is not a regular file",
            ));
        }
        if meta.len() > MAX_BOARD_FILE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "board file exceeds maximum allowed size",
            ));
        }
        fs::read_to_string(path)
    }

    /// Atomically saves a `BoardSnapshot` to disk (unique temp file + fsync + rename).
    /// When overwriting an existing named board, preserves a single best-effort `.json.bak` copy
    /// of the previous board version. Sanitizes non-finite floats before serialization.
    pub fn save(&self, snapshot: &BoardSnapshot) -> io::Result<PathBuf> {
        fs::create_dir_all(&self.dir)?;
        let stem = Self::stem_for(&snapshot.name);
        let path = self.dir.join(format!("{stem}.json"));

        let clean = snapshot.sanitized();
        let json = serde_json::to_string_pretty(&clean)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;

        let is_autosave = stem == AUTOSAVE_BOARD_NAME;
        if !is_autosave && path.is_file() {
            if let Ok(prev_json) = Self::read_bounded_json(&path) {
                let bak = self.dir.join(format!("{stem}.json.bak"));
                let _ = crate::preferences::write_file_atomic(&bak, prev_json.as_bytes(), false);
            }
        }
        // Named boards fsync for durability; debounced autosaves skip `FlushFileBuffers` so NTFS
        // never stalls the UI thread for 10-80ms during presentations.
        crate::preferences::write_file_atomic(&path, json.as_bytes(), !is_autosave)?;
        Ok(path)
    }

    /// Loads a saved `BoardSnapshot` by name, sanitizing loaded geometry.
    pub fn load(&self, name: &str) -> io::Result<BoardSnapshot> {
        let path = self.path_for(name);
        let data = Self::read_bounded_json(&path)?;
        let mut snap: BoardSnapshot =
            serde_json::from_str(&data).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        if snap.name.trim().is_empty() {
            snap.name = Self::stem_for(name);
        }
        Ok(snap.sanitized())
    }

    /// Loads the `.json.bak` backup copy of a previously overwritten named board, if present.
    pub fn restore_backup(&self, name: &str) -> io::Result<BoardSnapshot> {
        let path = self.backup_path_for(name);
        let data = Self::read_bounded_json(&path)?;
        let mut snap: BoardSnapshot =
            serde_json::from_str(&data).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        if snap.name.trim().is_empty() {
            snap.name = Self::stem_for(name);
        }
        Ok(snap.sanitized())
    }

    /// Deletes a saved board by name (and any associated `.json.bak` backup).
    /// Returns `Ok(true)` if the board was removed, `Ok(false)` if not found.
    pub fn delete(&self, name: &str) -> io::Result<bool> {
        let path = self.path_for(name);
        let _ = fs::remove_file(self.backup_path_for(name));
        match fs::remove_file(&path) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Returns lightweight metadata summaries (`BoardMeta`) for all named boards, sorted newest-first.
    pub fn list_summaries(&self) -> Vec<BoardMeta> {
        self.list()
    }

    /// Lists all named boards (excluding the internal autosave board), sorted newest-first.
    /// Gracefully skips corrupt JSON files, temp files, hidden files, and directories.
    pub fn list(&self) -> Vec<BoardMeta> {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut boards = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if stem == AUTOSAVE_BOARD_NAME || stem.starts_with('.') {
                continue;
            }
            if let Ok(data) = Self::read_bounded_json(&path) {
                if let Ok(mut snap) = serde_json::from_str::<BoardSnapshot>(&data) {
                    if snap.name.trim().is_empty() {
                        snap.name = stem.to_string();
                    }
                    let clean = snap.sanitized();
                    boards.push(BoardMeta {
                        name: clean.name,
                        created_at_unix: clean.created_at_unix,
                        stroke_count: clean.strokes.len(),
                        strip_count: clean.strips.len(),
                    });
                }
            }
        }
        boards.sort_by(|a, b| {
            b.created_at_unix
                .cmp(&a.created_at_unix)
                .then_with(|| a.name.cmp(&b.name))
        });
        boards
    }

    /// Saves the current canvas & typewriter state to the reserved `_last_session` board.
    pub fn save_autosave(
        &self,
        ink: &InkCanvas,
        typewriter: &TypewriterOverlay,
    ) -> io::Result<PathBuf> {
        self.save_autosave_with_stops(ink, typewriter, &[])
    }

    /// Saves the current canvas, typewriter strips, and Focus Stops to `_last_session`.
    pub fn save_autosave_with_stops(
        &self,
        ink: &InkCanvas,
        typewriter: &TypewriterOverlay,
        focus_stops: &[FocusStop],
    ) -> io::Result<PathBuf> {
        let snap = BoardSnapshot::capture_with_stops(AUTOSAVE_BOARD_NAME, ink, typewriter, focus_stops);
        self.save(&snap)
    }

    /// Loads the reserved `_last_session` board if present.
    pub fn load_autosave(&self) -> io::Result<BoardSnapshot> {
        self.load(AUTOSAVE_BOARD_NAME)
    }

    /// Deletes the reserved `_last_session` board if present.
    pub fn clear_autosave(&self) -> io::Result<bool> {
        self.delete(AUTOSAVE_BOARD_NAME)
    }
}

#[derive(Debug, Clone)]
pub enum HistoryAction {
    AddStroke(InkStroke),
    RemoveStroke {
        index: usize,
        stroke: InkStroke,
    },
    AddStrip(SavedStrip),
    RemoveStrip(SavedStrip),
    ClearAll {
        strokes: Vec<InkStroke>,
        strips: Vec<SavedStrip>,
    },
}

/// Unified undo/redo history covering both ink strokes and typewriter strips.
#[derive(Debug, Clone)]
pub struct UndoHistory {
    undo_stack: VecDeque<HistoryAction>,
    redo_stack: Vec<HistoryAction>,
    max_entries: usize,
}

impl Default for UndoHistory {
    fn default() -> Self {
        Self::new()
    }
}

impl UndoHistory {
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_MAX_HISTORY)
    }

    pub fn with_capacity(max_entries: usize) -> Self {
        Self {
            undo_stack: VecDeque::new(),
            redo_stack: Vec::new(),
            max_entries: max_entries.max(1),
        }
    }

    /// Records a new action, clearing the redo stack and capping history at `max_entries`.
    pub fn push(&mut self, action: HistoryAction) {
        self.redo_stack.clear();
        if self.undo_stack.len() >= self.max_entries {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(action);
    }

    /// Pops the most recent action from the undo stack and moves it to the redo stack.
    pub fn undo(&mut self) -> Option<HistoryAction> {
        let action = self.undo_stack.pop_back()?;
        self.redo_stack.push(action.clone());
        Some(action)
    }

    /// Pops the most recently undone action from the redo stack and moves it back to undo.
    pub fn redo(&mut self) -> Option<HistoryAction> {
        let action = self.redo_stack.pop()?;
        if self.undo_stack.len() >= self.max_entries {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(action.clone());
        Some(action)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo_stack.len()
    }

    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    /// Pops and directly applies the inverse of the last action to `ink` and `typewriter`.
    pub fn undo_apply(
        &mut self,
        ink: &mut InkCanvas,
        typewriter: &mut TypewriterOverlay,
        now: Instant,
    ) -> bool {
        let Some(action) = self.undo() else {
            return false;
        };
        match action {
            HistoryAction::AddStroke(expected) => {
                if let Some(idx) = ink
                    .strokes
                    .iter()
                    .rposition(|s| s.matches_geometry(&expected))
                {
                    let _ = ink.remove_stroke(idx);
                }
            }
            HistoryAction::RemoveStroke { index, mut stroke } => {
                stroke.finished_at = Some(now);
                if ink.hold_mode() {
                    stroke.fade_delay = None;
                }
                ink.insert_stroke(index, stroke);
            }
            HistoryAction::AddStrip(saved) => {
                let snap = saved.to_strip_snapshot();
                let _ = typewriter.remove_matching_strip(&snap);
            }
            HistoryAction::RemoveStrip(saved) => {
                typewriter.restore_strip(&saved.to_strip_snapshot(), now);
            }
            HistoryAction::ClearAll { strokes, strips } => {
                ink.clear();
                let hold = ink.hold_mode();
                for mut s in strokes {
                    s.finished_at = Some(now);
                    if hold {
                        s.fade_delay = None;
                    }
                    ink.push_stroke(s);
                }
                let snaps: Vec<StripSnapshot> =
                    strips.iter().map(SavedStrip::to_strip_snapshot).collect();
                typewriter.import_strips(&snaps, now);
            }
        }
        true
    }

    /// Pops and directly re-applies the last undone action to `ink` and `typewriter`.
    pub fn redo_apply(
        &mut self,
        ink: &mut InkCanvas,
        typewriter: &mut TypewriterOverlay,
        now: Instant,
    ) -> bool {
        let Some(action) = self.redo() else {
            return false;
        };
        match action {
            HistoryAction::AddStroke(mut stroke) => {
                stroke.finished_at = Some(now);
                if ink.hold_mode() {
                    stroke.fade_delay = None;
                }
                ink.push_stroke(stroke);
            }
            HistoryAction::RemoveStroke { index, stroke } => {
                if ink
                    .strokes
                    .get(index)
                    .is_some_and(|s| s.matches_geometry(&stroke))
                {
                    let _ = ink.remove_stroke(index);
                } else if let Some(idx) = ink
                    .strokes
                    .iter()
                    .rposition(|s| s.matches_geometry(&stroke))
                {
                    let _ = ink.remove_stroke(idx);
                }
            }
            HistoryAction::AddStrip(saved) => {
                typewriter.restore_strip(&saved.to_strip_snapshot(), now);
            }
            HistoryAction::RemoveStrip(saved) => {
                // Only remove the matching strip; never fall back to deleting an unrelated strip
                // if the original already exited/expired on its own.
                let snap = saved.to_strip_snapshot();
                let _ = typewriter.remove_matching_strip(&snap);
            }
            HistoryAction::ClearAll { .. } => {
                ink.clear();
                typewriter.clear();
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_board_dir(suffix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "tinytypehand_boards_test_{}_{}_{}",
            std::process::id(),
            nanos,
            suffix
        ))
    }

    #[test]
    fn sanitize_board_names() {
        assert_eq!(BoardStore::sanitize_name("Q3 Architecture!"), "Q3_Architecture");
        assert_eq!(BoardStore::sanitize_name("  hello   world  "), "hello_world");
        assert_eq!(BoardStore::sanitize_name("../../../etc/passwd"), "etcpasswd");
        assert_eq!(BoardStore::sanitize_name("   "), "board");
    }

    #[test]
    fn board_store_save_load_list_delete_and_autosave() {
        let dir = temp_board_dir("crud");
        let store = BoardStore::with_dir(dir.clone());
        let now = Instant::now();

        let mut ink = InkCanvas::new([1.0, 0.2, 0.2, 1.0]);
        ink.set_hold_mode(true);
        ink.begin(Point::new(10.0, 20.0), 5.0);
        ink.extend(Point::new(80.0, 40.0));
        ink.set_arrow(true);
        ink.end(0.0);

        let mut tw = TypewriterOverlay::new();
        tw.set_hold_mode(true);
        for ch in "Hello Board".chars() {
            tw.type_char(ch, 200.0, 300.0, 1440.0, [0.4, 0.6, 1.0, 1.0], now);
        }
        tw.commit_line(now);

        // Save named board.
        let snap = BoardSnapshot::capture("Demo Slide 1", &ink, &tw);
        assert_eq!(snap.strokes.len(), 1);
        assert_eq!(snap.strips.len(), 1);
        store.save(&snap).expect("save named board");

        // Save autosave board (should NOT appear in `list()`).
        store.save_autosave(&ink, &tw).expect("save autosave");
        let listed = store.list();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "Demo Slide 1");
        assert_eq!(listed[0].stroke_count, 1);
        assert_eq!(listed[0].strip_count, 1);

        // Load & apply to fresh canvas/typewriter.
        let loaded = store.load("Demo Slide 1").expect("load named board");
        assert_eq!(loaded.strokes.len(), 1);
        assert!(loaded.strokes[0].arrow);
        assert_eq!(loaded.strips[0].text, "Hello Board");

        let mut ink2 = InkCanvas::new([0.0, 0.0, 0.0, 1.0]);
        let mut tw2 = TypewriterOverlay::new();
        loaded.apply_to(&mut ink2, &mut tw2, now);
        assert_eq!(ink2.strokes.len(), 1);
        assert_eq!(tw2.strips().len(), 1);
        assert_eq!(tw2.strips()[0].text(), "Hello Board");

        // Autosave roundtrip & cleanup.
        let auto = store.load_autosave().expect("load autosave");
        assert_eq!(auto.name, AUTOSAVE_BOARD_NAME);
        assert!(store.clear_autosave().expect("clear autosave"));
        assert!(!store.clear_autosave().expect("clear autosave again"));

        // Delete named board.
        assert!(store.delete("Demo Slide 1").expect("delete named board"));
        assert!(store.list().is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn undo_history_capacity_and_apply() {
        let mut history = UndoHistory::with_capacity(3);
        let mut ink = InkCanvas::new([1.0, 0.0, 0.0, 1.0]);
        let mut tw = TypewriterOverlay::new();
        let now = Instant::now();

        let s1 = InkStroke::straight_line(
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            [1.0, 0.0, 0.0, 1.0],
            4.0,
            false,
            false,
        );
        ink.push_stroke(s1.clone());
        history.push(HistoryAction::AddStroke(s1));

        let strip = SavedStrip {
            text: "Note".to_string(),
            anchor: [100.0, 120.0],
            font_size: FONT_SIZE_PX,
            color: [0.2, 0.8, 1.0, 1.0],
            pinned: true,
        };
        tw.restore_strip(&strip.to_strip_snapshot(), now);
        history.push(HistoryAction::AddStrip(strip.clone()));

        assert_eq!(ink.strokes.len(), 1);
        assert_eq!(tw.strips().len(), 1);

        // Undo AddStrip -> strip removed.
        assert!(history.undo_apply(&mut ink, &mut tw, now));
        assert_eq!(tw.strips().len(), 0);
        assert!(history.can_redo());

        // Redo AddStrip -> strip restored.
        assert!(history.redo_apply(&mut ink, &mut tw, now));
        assert_eq!(tw.strips().len(), 1);

        // ClearAll + undo restores everything.
        let all_strokes = ink.strokes.clone();
        let all_strips: Vec<SavedStrip> = tw.export_strips().iter().map(SavedStrip::from).collect();
        ink.clear();
        tw.clear();
        history.push(HistoryAction::ClearAll {
            strokes: all_strokes,
            strips: all_strips,
        });
        assert!(ink.strokes.is_empty());
        assert!(tw.strips().is_empty());

        assert!(history.undo_apply(&mut ink, &mut tw, now));
        assert_eq!(ink.strokes.len(), 1);
        assert_eq!(tw.strips().len(), 1);

        // Capacity cap enforcement (max 3).
        for i in 0..5 {
            history.push(HistoryAction::AddStrip(SavedStrip {
                text: format!("Item {i}"),
                anchor: [0.0, 0.0],
                font_size: FONT_SIZE_PX,
                color: [1.0, 1.0, 1.0, 1.0],
                pinned: true,
            }));
        }
        assert_eq!(history.undo_len(), 3);
    }

    #[test]
    fn loaded_board_stays_visible_after_time_passes() {
        use crate::typewriter::StripPhase;
        use std::time::Duration;

        let t0 = Instant::now();
        let snap = BoardSnapshot {
            version: CURRENT_BOARD_VERSION,
            name: "Persistent Slide".to_string(),
            created_at_unix: 1_700_000_000,
            strokes: vec![SavedStroke {
                points: vec![[10.0, 10.0], [100.0, 50.0]],
                color: [1.0, 0.2, 0.2, 1.0],
                width: 5.0,
                arrow: true,
                highlighter: false,
            }],
            strips: vec![SavedStrip {
                text: "Key Takeaway".to_string(),
                anchor: [200.0, 200.0],
                font_size: FONT_SIZE_PX,
                color: [0.3, 0.7, 1.0, 1.0],
                // Even if saved while unpinned, loading a board pins it so it won't vanish.
                pinned: false,
            }],
            focus_stops: Vec::new(),
        };

        let mut ink = InkCanvas::new([1.0, 0.0, 0.0, 1.0]);
        let mut tw = TypewriterOverlay::new();
        snap.apply_to(&mut ink, &mut tw, t0);

        assert_eq!(ink.strokes.len(), 1);
        assert_eq!(ink.strokes[0].finished_at, Some(t0));
        assert!(ink.strokes[0].fade_delay.is_none());
        assert_eq!(tw.strips().len(), 1);
        assert_eq!(tw.strips()[0].phase, StripPhase::Pinned);

        // Simulate 60 seconds passing with no hover and hold_mode off.
        let t_later = t0 + Duration::from_secs(60);
        ink.prune(t_later);
        tw.update(t_later, 30.0, 0.0, 0.0, 1440.0, 900.0, [0.3, 0.7, 1.0, 1.0]);

        assert_eq!(ink.strokes.len(), 1);
        assert!((ink.strokes[0].opacity(t_later) - 1.0).abs() < 1e-6);
        assert_eq!(tw.strips().len(), 1);
        assert_eq!(tw.strips()[0].phase, StripPhase::Pinned);
    }

    #[test]
    fn sanitize_handles_reserved_names_unicode_and_utf8_truncation() {
        // Windows reserved device names are disambiguated.
        assert_eq!(BoardStore::sanitize_name("CON"), "board_CON");
        assert_eq!(BoardStore::sanitize_name("nul"), "board_nul");
        assert_eq!(BoardStore::sanitize_name("COM1"), "board_COM1");
        assert_eq!(BoardStore::sanitize_name("lpt9"), "board_lpt9");

        // Unicode names are preserved and distinct (no collision onto "board").
        assert_eq!(BoardStore::sanitize_name("日本語"), "日本語");
        assert_eq!(BoardStore::sanitize_name("Łódź 2026"), "Łódź_2026");

        // Long multi-byte Unicode name truncates safely on UTF-8 boundaries <= 64 bytes.
        let long_cjk = "漢".repeat(40);
        let sanitized = BoardStore::sanitize_name(&long_cjk);
        assert!(sanitized.len() <= 64);
        assert!(!sanitized.is_empty());

        // Path traversal and dot-only names remain safe.
        assert_eq!(BoardStore::sanitize_name(".."), "board");
        assert_eq!(BoardStore::sanitize_name("/\\.."), "board");
    }

    #[test]
    fn corrupt_json_partial_json_and_non_finite_save_resilience() {
        let dir = temp_board_dir("resilience");
        let store = BoardStore::with_dir(dir.clone());
        fs::create_dir_all(&dir).unwrap();

        // Corrupt JSON file, empty file, hidden temp file, and a directory named *.json.
        fs::write(dir.join("corrupt.json"), "{ not valid json").unwrap();
        fs::write(dir.join("empty.json"), "").unwrap();
        fs::write(dir.join(".orphan.1.0.json.tmp"), "{}").unwrap();
        fs::create_dir_all(dir.join("subdir.json")).unwrap();

        // Partial JSON with missing optional fields should still deserialize cleanly.
        fs::write(
            dir.join("legacy.json"),
            r#"{"strokes":[{"points":[[1.0,2.0],[3.0,4.0]]}],"strips":[{"text":"Hi","anchor":[10.0,20.0]}]}"#,
        )
        .unwrap();

        // Save a snapshot containing NaN/Inf floats: must sanitize instead of writing invalid JSON `null`.
        let dirty = BoardSnapshot {
            version: CURRENT_BOARD_VERSION,
            name: "日本語 Slide".to_string(),
            created_at_unix: 1_700_000_100,
            strokes: vec![SavedStroke {
                points: vec![[10.0, 20.0], [f32::NAN, 30.0], [50.0, 60.0]],
                color: [1.0, f32::INFINITY, 0.2, 1.0],
                width: f32::NAN,
                arrow: false,
                highlighter: false,
            }],
            strips: vec![SavedStrip {
                text: "Clean".to_string(),
                anchor: [f32::NAN, 120.0],
                font_size: -5.0,
                color: [0.5, 0.5, 0.5, 1.0],
                pinned: true,
            }],
            focus_stops: Vec::new(),
        };
        store.save(&dirty).expect("save sanitized board");

        // No .tmp files left behind from our save.
        let loaded = store.load("日本語 Slide").expect("reload sanitized board");
        assert_eq!(loaded.strokes.len(), 1);
        assert_eq!(loaded.strokes[0].points.len(), 2);
        assert!(loaded.strokes[0].width.is_finite());
        assert!(loaded.strips[0].anchor[0].is_finite());
        assert!(loaded.strips[0].font_size >= 8.0);

        // Corrupt board returns InvalidData error instead of panicking.
        assert_eq!(
            store.load("corrupt").unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );

        // Legacy partial JSON loads with sensible defaults and stem name fallback.
        let legacy = store.load("legacy").expect("load partial legacy board");
        assert_eq!(legacy.name, "legacy");
        assert_eq!(legacy.strokes.len(), 1);
        assert_eq!(legacy.strips.len(), 1);

        // list() returns both valid boards and skips corrupt/empty/tmp/dir entries.
        let listed = store.list();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].name, "日本語 Slide");
        assert_eq!(listed[1].name, "legacy");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn undo_refreshes_fading_strokes_and_avoids_wrong_stroke_removal_after_prune() {
        use std::time::Duration;

        let t0 = Instant::now();
        let mut ink = InkCanvas::new([1.0, 0.0, 0.0, 1.0]);
        let mut tw = TypewriterOverlay::new();
        let mut history = UndoHistory::new();

        // Stroke 0: pinned persistent stroke.
        let pinned = InkStroke::straight_line(
            Point::new(0.0, 0.0),
            Point::new(50.0, 0.0),
            [0.0, 1.0, 0.0, 1.0],
            4.0,
            false,
            false,
        );
        ink.push_stroke(pinned.clone());
        history.push(HistoryAction::AddStroke(pinned));

        // Stroke 1: fading stroke that will expire after 1.6s.
        let fading = InkStroke::from_parts(
            vec![Point::new(0.0, 40.0), Point::new(50.0, 40.0)],
            [1.0, 0.0, 0.0, 1.0],
            4.0,
            false,
            false,
            Some(t0),
            Some(Duration::from_secs(1)),
        );
        ink.push_stroke(fading.clone());
        history.push(HistoryAction::AddStroke(fading.clone()));

        // Let Stroke 1 expire and get pruned.
        let t_late = t0 + Duration::from_secs(5);
        ink.prune(t_late);
        assert_eq!(ink.strokes.len(), 1);

        // Undoing AddStroke(fading) must NOT delete the unrelated pinned Stroke 0!
        assert!(history.undo_apply(&mut ink, &mut tw, t_late));
        assert_eq!(ink.strokes.len(), 1);
        assert!((ink.strokes[0].points[0].y - 0.0).abs() < 1e-4);

        // Redoing AddStroke(fading) refreshes `finished_at = t_late` so it does NOT instantly vanish!
        assert!(history.redo_apply(&mut ink, &mut tw, t_late));
        assert_eq!(ink.strokes.len(), 2);
        ink.prune(t_late + Duration::from_millis(50));
        assert_eq!(ink.strokes.len(), 2);
    }

    #[test]
    fn board_versioning_overwrite_backup_and_list_summaries() {
        let dir = temp_board_dir("version_bak");
        let store = BoardStore::with_dir(dir.clone());
        let now = Instant::now();

        let mut ink = InkCanvas::new([1.0, 0.2, 0.2, 1.0]);
        let mut tw = TypewriterOverlay::new();
        ink.push_stroke(InkStroke::straight_line(
            Point::new(0.0, 0.0),
            Point::new(40.0, 0.0),
            [1.0, 0.0, 0.0, 1.0],
            4.0,
            false,
            false,
        ));
        tw.paste_text("V1", 100.0, 100.0, 1440.0, [0.4, 0.7, 1.0, 1.0], now);
        tw.commit_line(now);

        // Save V1 of "Architecture".
        let v1 = BoardSnapshot::capture("Architecture", &ink, &tw);
        assert_eq!(v1.version, CURRENT_BOARD_VERSION);
        store.save(&v1).expect("save v1");
        assert!(
            !dir.join("Architecture.json.bak").exists(),
            "first save should not create a .bak file"
        );

        // Overwrite with V2 (2 strokes, 1 strip).
        ink.push_stroke(InkStroke::straight_line(
            Point::new(0.0, 20.0),
            Point::new(80.0, 20.0),
            [0.0, 1.0, 0.0, 1.0],
            5.0,
            true,
            false,
        ));
        let v2 = BoardSnapshot::capture("Architecture", &ink, &tw);
        store.save(&v2).expect("overwrite with v2");

        // .json.bak holds V1, current .json holds V2, and list_summaries ignores .bak!
        assert!(dir.join("Architecture.json.bak").exists());
        let current = store.load("Architecture").expect("load v2");
        assert_eq!(current.version, CURRENT_BOARD_VERSION);
        assert_eq!(current.strokes.len(), 2);

        let backup = store.restore_backup("Architecture").expect("restore v1 backup");
        assert_eq!(backup.strokes.len(), 1);
        assert_eq!(backup.strips[0].text, "V1");

        let summaries = store.list_summaries();
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].name, "Architecture");
        assert_eq!(summaries[0].stroke_count, 2);
        assert_eq!(summaries[0].strip_count, 1);

        // Legacy JSON missing "version" field defaults to CURRENT_BOARD_VERSION.
        fs::write(
            dir.join("NoVersion.json"),
            r#"{"name":"NoVersion","created_at_unix":100,"strokes":[],"strips":[]}"#,
        )
        .unwrap();
        let legacy = store.load("NoVersion").expect("load unversioned board");
        assert_eq!(legacy.version, CURRENT_BOARD_VERSION);

        // Deleting board removes both .json and .json.bak.
        assert!(store.delete("Architecture").expect("delete board"));
        assert!(!dir.join("Architecture.json.bak").exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn redo_remove_strip_does_not_delete_unrelated_strip_when_original_already_gone() {
        let now = Instant::now();
        let mut ink = InkCanvas::new([1.0, 0.0, 0.0, 1.0]);
        let mut tw = TypewriterOverlay::new();
        let mut history = UndoHistory::new();

        let keep = SavedStrip {
            text: "Keep Me".to_string(),
            anchor: [100.0, 100.0],
            font_size: FONT_SIZE_PX,
            color: [0.4, 0.7, 1.0, 1.0],
            pinned: true,
        };
        let ephemeral = SavedStrip {
            text: "Gone Strip".to_string(),
            anchor: [400.0, 400.0],
            font_size: FONT_SIZE_PX,
            color: [0.4, 0.7, 1.0, 1.0],
            pinned: false,
        };
        tw.restore_strip(&keep.to_strip_snapshot(), now);
        history.push(HistoryAction::RemoveStrip(ephemeral.clone()));

        // Undo restores `ephemeral`, then simulate `ephemeral` expiring/being removed externally.
        assert!(history.undo_apply(&mut ink, &mut tw, now));
        assert_eq!(tw.strips().len(), 2);
        assert!(tw.remove_matching_strip(&ephemeral.to_strip_snapshot()));
        assert_eq!(tw.strips().len(), 1);

        // Redoing RemoveStrip(ephemeral) must leave `keep` intact!
        assert!(history.redo_apply(&mut ink, &mut tw, now));
        assert_eq!(tw.strips().len(), 1);
        assert_eq!(tw.strips()[0].text(), "Keep Me");
    }
}
