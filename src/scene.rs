use crate::ink::{InkCanvas, InkStroke, Point};
use crate::preferences::Preferences;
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

fn default_font_size() -> f32 {
    FONT_SIZE_PX
}

fn default_true() -> bool {
    true
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedStroke {
    pub points: Vec<[f32; 2]>,
    pub color: [f32; 4],
    pub width: f32,
    #[serde(default)]
    pub arrow: bool,
    #[serde(default)]
    pub highlighter: bool,
}

impl From<&InkStroke> for SavedStroke {
    fn from(stroke: &InkStroke) -> Self {
        Self {
            points: stroke.points.iter().map(|p| [p.x, p.y]).collect(),
            color: stroke.color,
            width: stroke.width,
            arrow: stroke.arrow,
            highlighter: stroke.highlighter,
        }
    }
}

impl SavedStroke {
    /// Restores a saved stroke as a pinned (non-fading) `InkStroke`.
    pub fn to_ink_stroke(&self) -> InkStroke {
        InkStroke {
            points: self.points.iter().map(|&[x, y]| Point::new(x, y)).collect(),
            color: self.color,
            width: self.width,
            arrow: self.arrow,
            highlighter: self.highlighter,
            finished_at: Some(Instant::now()),
            fade_delay: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedStrip {
    pub text: String,
    pub anchor: [f32; 2],
    #[serde(default = "default_font_size")]
    pub font_size: f32,
    pub color: [f32; 4],
    #[serde(default = "default_true")]
    pub pinned: bool,
}

impl From<&StripSnapshot> for SavedStrip {
    fn from(snap: &StripSnapshot) -> Self {
        Self {
            text: snap.text.clone(),
            anchor: [snap.anchor_x, snap.anchor_y],
            font_size: snap.font_size,
            color: snap.accent_color,
            pinned: snap.pinned,
        }
    }
}

impl SavedStrip {
    pub fn to_strip_snapshot(&self) -> StripSnapshot {
        StripSnapshot {
            text: self.text.clone(),
            anchor_x: self.anchor[0],
            anchor_y: self.anchor[1],
            font_size: self.font_size,
            accent_color: self.color,
            pinned: self.pinned,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoardSnapshot {
    pub name: String,
    pub created_at_unix: u64,
    #[serde(default)]
    pub strokes: Vec<SavedStroke>,
    #[serde(default)]
    pub strips: Vec<SavedStrip>,
}

impl BoardSnapshot {
    /// Captures all current ink strokes and non-exiting typewriter strips into a `BoardSnapshot`.
    pub fn capture(
        name: impl Into<String>,
        ink: &InkCanvas,
        typewriter: &TypewriterOverlay,
    ) -> Self {
        let strokes = ink
            .strokes
            .iter()
            .filter(|s| !s.points.is_empty())
            .map(SavedStroke::from)
            .collect();
        let strips = typewriter
            .export_strips()
            .iter()
            .map(SavedStrip::from)
            .collect();
        Self {
            name: name.into(),
            created_at_unix: now_unix_secs(),
            strokes,
            strips,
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
        self.strokes.is_empty() && self.strips.is_empty()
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
    pub fn sanitize_name(name: &str) -> String {
        let trimmed = name.trim();
        let mut out = String::with_capacity(trimmed.len().min(64));
        let mut prev_underscore = false;
        for ch in trimmed.chars() {
            if out.len() >= 64 {
                break;
            }
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                out.push(ch);
                prev_underscore = ch == '_';
            } else if ch.is_whitespace() && !prev_underscore && !out.is_empty() {
                out.push('_');
                prev_underscore = true;
            }
        }
        let cleaned = out.trim_matches(|c| c == '_' || c == '-');
        if cleaned.is_empty() {
            "board".to_string()
        } else {
            cleaned.to_string()
        }
    }

    fn path_for(&self, name: &str) -> PathBuf {
        let stem = if name == AUTOSAVE_BOARD_NAME {
            AUTOSAVE_BOARD_NAME.to_string()
        } else {
            Self::sanitize_name(name)
        };
        self.dir.join(format!("{stem}.json"))
    }

    /// Atomically saves a `BoardSnapshot` to disk (`.json.tmp` + rename).
    pub fn save(&self, snapshot: &BoardSnapshot) -> io::Result<PathBuf> {
        fs::create_dir_all(&self.dir)?;
        let path = self.path_for(&snapshot.name);
        let tmp = path.with_extension("json.tmp");
        let json = serde_json::to_string_pretty(snapshot)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        fs::write(&tmp, json)?;
        fs::rename(&tmp, &path)?;
        Ok(path)
    }

    /// Loads a saved `BoardSnapshot` by name.
    pub fn load(&self, name: &str) -> io::Result<BoardSnapshot> {
        let path = self.path_for(name);
        let data = fs::read_to_string(&path)?;
        serde_json::from_str(&data).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }

    /// Deletes a saved board by name. Returns `Ok(true)` if removed, `Ok(false)` if not found.
    pub fn delete(&self, name: &str) -> io::Result<bool> {
        let path = self.path_for(name);
        match fs::remove_file(&path) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Lists all named boards (excluding the internal autosave board), sorted newest-first.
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
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            if stem == AUTOSAVE_BOARD_NAME {
                continue;
            }
            if let Ok(data) = fs::read_to_string(&path) {
                if let Ok(snap) = serde_json::from_str::<BoardSnapshot>(&data) {
                    boards.push(BoardMeta {
                        name: snap.name,
                        created_at_unix: snap.created_at_unix,
                        stroke_count: snap.strokes.len(),
                        strip_count: snap.strips.len(),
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
        let snap = BoardSnapshot::capture(AUTOSAVE_BOARD_NAME, ink, typewriter);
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
            HistoryAction::AddStroke(_) => {
                let _ = ink.pop_stroke();
            }
            HistoryAction::RemoveStroke { index, stroke } => {
                ink.insert_stroke(index, stroke);
            }
            HistoryAction::AddStrip(_) => {
                let _ = typewriter.pop_last_strip();
            }
            HistoryAction::RemoveStrip(saved) => {
                typewriter.restore_strip(&saved.to_strip_snapshot(), now);
            }
            HistoryAction::ClearAll { strokes, strips } => {
                ink.clear();
                for s in strokes {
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
            HistoryAction::AddStroke(stroke) => {
                ink.push_stroke(stroke);
            }
            HistoryAction::RemoveStroke { index, .. } => {
                let _ = ink.remove_stroke(index);
            }
            HistoryAction::AddStrip(saved) => {
                typewriter.restore_strip(&saved.to_strip_snapshot(), now);
            }
            HistoryAction::RemoveStrip(_) => {
                let _ = typewriter.pop_last_strip();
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
}
