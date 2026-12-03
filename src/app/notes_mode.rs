//! The notes section of the sidebar: the notebook tree, note commands and
//! links between notes.

use std::path::{Path, PathBuf};

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use super::{App, Confirm, ConfirmKind, Focus, Level, Overlay};
use crate::fileio;
use crate::notes::{self, Moved, Notebook, RowKind};

impl App {
    /// The notebook folder from the settings (or the default).
    pub fn notes_root(&self) -> PathBuf {
        self.settings.notes_dir.clone().unwrap_or_else(notes::default_root)
    }

    /// The notebook, created (folder included) on first use.
    pub(super) fn notebook(&mut self) -> Option<&mut Notebook> {
        // Tabs hold fully resolved paths (fileio::absolute), so the notebook
        // root is resolved the same way, once its folder exists.
        let root = fileio::absolute(&self.notes_root());
        if self.notes.as_ref().is_none_or(|nb| nb.root != root) {
            // Every folder starts collapsed.
            let mut nb = Notebook::new(root, []);
            if let Err(e) = nb.ensure_root() {
                self.msg(Level::Error, format!("-!- can't create the notebook folder: {e}"));
                return None;
            }
            nb.root = fileio::absolute(&nb.root);
            self.notes = Some(nb);
        }
        let nb = self.notes.as_mut()?;
        if nb.filter.is_none() {
            nb.refresh();
        }
        Some(nb)
    }

    /// Re-reads the tree after files changed (no-op unless notes are in use).
    pub(super) fn refresh_notes(&mut self) {
        if let Some(nb) = self.notes.as_mut() {
            nb.refresh();
        }
    }

    /// Saves the notebook folder and section visibility when the layout is
    /// remembered. (Expanded folders are not kept: the tree starts collapsed.)
    fn save_notes_state(&mut self) {
        if self.settings.remember_layout {
            if let Err(e) = self.settings.save() {
                self.msg(Level::Error, format!("-!- could not save settings: {e}"));
            }
        }
    }

    /// Shows or hides the notes section of the sidebar.
    pub(super) fn set_notes_sidebar(&mut self, on: bool) {
        self.settings.notes_sidebar = on;
        if on {
            self.settings.sidebar = true;
            self.msg(Level::Info, "-!- notes section shown (Alt-N jumps to it)");
        } else {
            if self.focus == Focus::Notes {
                self.focus = Focus::Editor;
            }
            self.msg(Level::Info, "-!- notes section hidden (Alt-N shows it again)");
        }
    }

    /// Alt-N: jumps to the notes section, or back to the text from it.
    pub(super) fn focus_notes(&mut self) {
        if self.focus == Focus::Notes {
            self.focus = Focus::Editor;
        } else {
            self.focus_notes_section();
        }
    }

    /// Moves the focus to the notes section (showing it and opening the
    /// notebook, created on first use).
    pub(super) fn focus_notes_section(&mut self) {
        self.settings.notes_sidebar = true;
        self.settings.notes_collapsed = false;
        self.settings.sidebar = true;
        let first = self.notes.is_none();
        let Some(nb) = self.notebook() else { return };
        let root = nb.root.display().to_string();
        let empty = nb.rows.is_empty();
        self.focus = Focus::Notes;
        if first {
            let tip = if empty { "press n to write your first note" } else { "Enter opens, n new note, f folder, ? keys" };
            self.msg(Level::Info, format!("-!- notes: {root} ({tip})"));
        }
    }

    /// Opens a note in a tab (or switches to it) and selects it in the tree.
    fn open_note(&mut self, path: &Path, focus_editor: bool) {
        match self.docs.iter().position(|d| d.path.as_deref() == Some(path)) {
            Some(i) => self.switch_to(i),
            None => self.open_path(path),
        }
        if let Some(nb) = self.notes.as_mut() {
            nb.reveal(path);
        }
        self.focus = if focus_editor || !self.settings.notes_sidebar { Focus::Editor } else { Focus::Notes };
    }

    /// The note or folder an operation applies to: the tree selection when
    /// the tree has focus, otherwise the current document if it is a note.
    fn note_subject(&mut self) -> Option<PathBuf> {
        let from_tree = self.focus == Focus::Notes;
        let doc_path = self.doc().path.clone();
        let nb = self.notebook()?;
        let doc_note = doc_path.filter(|p| nb.contains(p) && p.is_file());
        let selected = nb.selected().map(|r| r.path.clone());
        if from_tree { selected.or(doc_note) } else { doc_note.or(selected) }
    }

    /// Opens the command line with `prefill`, coming back to the tree after.
    fn note_prompt(&mut self, prefill: &str) {
        self.return_focus = (self.focus == Focus::Notes).then_some(Focus::Notes);
        self.prompt(prefill, false);
    }

    fn folder_prefix(nb: &Notebook, dir: &Path) -> String {
        let rel = nb.rel(dir);
        if rel.is_empty() { rel } else { format!("{rel}/") }
    }

    pub(super) fn notes_action_new(&mut self, folder: bool) {
        let from_doc = self.focus != Focus::Notes;
        let doc_dir = self.doc().path.clone().and_then(|p| p.parent().map(Path::to_path_buf));
        let Some(nb) = self.notebook() else { return };
        let dir = match doc_dir.filter(|d| from_doc && nb.contains(d)) {
            Some(d) => d,
            None => nb.target_folder(),
        };
        let prefix = Self::folder_prefix(nb, &dir);
        let cmd = if folder { "/notefolder" } else { "/note" };
        self.note_prompt(&format!("{cmd} {prefix}"));
    }

    pub(super) fn notes_action_rename(&mut self) {
        let Some(p) = self.note_subject() else { return self.msg(Level::Warn, "-!- select a note or folder first") };
        let name = notes::display_name(&p);
        self.note_target = Some(p);
        self.note_prompt(&format!("/noterename {name}"));
    }

    pub(super) fn notes_action_move(&mut self) {
        let Some(p) = self.note_subject() else { return self.msg(Level::Warn, "-!- select a note or folder first") };
        let Some(nb) = self.notes.as_ref() else { return };
        let parent = p.parent().map(Path::to_path_buf).unwrap_or_else(|| nb.root.clone());
        let prefix = Self::folder_prefix(nb, &parent);
        self.note_target = Some(p);
        self.note_prompt(&format!("/notemove {prefix}"));
    }

    pub(super) fn notes_action_delete(&mut self) {
        let target = self.note_target.take();
        let Some(p) = target.or_else(|| self.note_subject()) else { return self.msg(Level::Warn, "-!- select a note or folder first") };
        let Some(nb) = self.notes.as_ref() else { return };
        if p == nb.root {
            return;
        }
        let what = if p.is_dir() {
            let n = nb.all_notes().iter().filter(|n| n.starts_with(&p)).count();
            format!("the folder \"{}\" and the {n} note(s) in it", nb.rel(&p))
        } else {
            format!("\"{}\"", nb.rel(&p).trim_end_matches(".md"))
        };
        self.overlay = Some(Overlay::Confirm(Confirm {
            title: "Delete",
            message: format!("Move {what} to the notebook's .trash folder?"),
            kind: ConfirmKind::DeleteNote(p),
            three_way: false,
        }));
    }

    pub(super) fn delete_note(&mut self, path: &Path) {
        if self.docs.iter().any(|d| d.is_dirty() && d.path.as_deref().is_some_and(|p| p.starts_with(path))) {
            self.msg(Level::Warn, "-!- save or close the open notes first (they have unsaved changes)");
            return;
        }
        while let Some(i) = self.docs.iter().position(|d| d.path.as_deref().is_some_and(|p| p.starts_with(path))) {
            self.close_tab(i, true);
        }
        let Some(nb) = self.notebook() else { return };
        let result = nb.trash(path);
        let rel = result.as_ref().map(|t| nb.rel(t));
        nb.refresh();
        match rel {
            Ok(rel) => self.msg(Level::Info, format!("-!- moved to {rel}")),
            Err(e) => self.msg(Level::Error, format!("-!- delete failed: {e}")),
        }
    }

    /// Updates open tabs after files were renamed or moved.
    fn apply_moves(&mut self, moves: &[Moved]) {
        for d in &mut self.docs {
            if let Some(new) = d.path.as_deref().and_then(|p| notes::remap(p, moves)) {
                d.name = fileio::file_name(&new);
                d.path = Some(new);
            }
        }
    }

    /// Rewrites `[[old]]` links in every note and returns how many notes
    /// changed. Open notes are edited in their tab (undoable); notes that
    /// had no unsaved changes are saved again straight away.
    fn relink_all(&mut self, old: &str, new: &str) -> usize {
        let Some(nb) = self.notes.as_ref() else { return 0 };
        let mut changed = 0;
        for p in nb.all_notes() {
            if let Some(i) = self.docs.iter().position(|d| d.path.as_deref() == Some(p.as_path())) {
                let d = &mut self.docs[i];
                let edits: Vec<(usize, String)> =
                    d.lines.iter().enumerate().filter_map(|(l, t)| notes::relink(t, old, new).map(|n| (l, n))).collect();
                if edits.is_empty() {
                    continue;
                }
                let was_clean = !d.is_dirty();
                let cursor = d.cursor;
                d.transact(crate::document::EditKind::Other, |d| {
                    for (l, text) in &edits {
                        d.replace_line(*l, text);
                    }
                });
                d.cursor = d.clamp(cursor);
                changed += 1;
                if was_clean {
                    self.write_doc(i, &p, false);
                }
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&p) else { continue };
            if let Some(out) = notes::relink(&text, old, new) {
                if std::fs::write(&p, out).is_ok() {
                    changed += 1;
                }
            }
        }
        changed
    }

    pub(super) fn follow_link(&mut self) {
        let d = self.doc();
        let (line, col, from) = (d.lines[d.cursor.line].clone(), d.cursor.col, d.path.clone());
        let Some(link) = notes::link_at(&line, col) else {
            self.msg(Level::Warn, "-!- no [[link]] or [text](note.md) link under the cursor");
            return;
        };
        let Some(nb) = self.notebook() else { return };
        let found = nb.find_link(&link, from.as_deref());
        let path = match found {
            Some(p) => p,
            None => match nb.new_link_path(&link, from.as_deref()) {
                Ok(p) => p,
                Err(e) => return self.msg(Level::Warn, format!("-!- can't create that note: {e}")),
            },
        };
        let existed = path.exists();
        if !existed {
            if let Err(e) = notes::write_new(&path) {
                return self.msg(Level::Error, format!("-!- {e}"));
            }
        }
        self.open_note(&path, true);
        if !existed {
            let shown = self.notes.as_ref().map_or_else(|| path.display().to_string(), |nb| nb.rel(&path));
            self.msg(Level::Info, format!("-!- created {shown}"));
        }
    }

    /// Keys for the notes tree. `?` lists them.
    pub(super) fn handle_notes_key(&mut self, key: KeyEvent) {
        if self.settings.notes_collapsed {
            // Folded to its heading: unfold, or leave.
            match key.code {
                KeyCode::Char('c') | KeyCode::Enter | KeyCode::Char(' ') | KeyCode::Right => {
                    self.run(crate::menu::Action::CollapseNotes)
                }
                KeyCode::Char('w') => {
                    self.focus = Focus::Sidebar;
                    self.sidebar_sel = self.active;
                }
                KeyCode::Esc | KeyCode::Tab | KeyCode::Left => self.focus = Focus::Editor,
                _ => {}
            }
            return;
        }
        let Some(nb) = self.notebook() else {
            self.focus = Focus::Editor;
            return;
        };
        let n = nb.rows.len();
        let row = nb.selected().cloned();
        let last = n.saturating_sub(1);
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => nb.sel = nb.sel.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => nb.sel = (nb.sel + 1).min(last),
            KeyCode::PageUp => nb.sel = nb.sel.saturating_sub(10),
            KeyCode::PageDown => nb.sel = (nb.sel + 10).min(last),
            KeyCode::Home => nb.sel = 0,
            KeyCode::End => nb.sel = last,
            KeyCode::Right | KeyCode::Char('l') => match row {
                Some(r) if matches!(r.kind, RowKind::Folder { open: false, .. }) => {
                    nb.set_open(&r.path, true);
                }
                Some(r) if r.kind == RowKind::Note => self.open_note(&r.path, false),
                Some(_) => nb.sel = (nb.sel + 1).min(last),
                None => {}
            },
            KeyCode::Left | KeyCode::Char('h') => match row {
                Some(r) if matches!(r.kind, RowKind::Folder { open: true, .. }) => {
                    nb.set_open(&r.path, false);
                }
                Some(r) => {
                    let parent = r.path.parent().map(Path::to_path_buf);
                    if let Some(i) = nb.rows.iter().position(|x| Some(&x.path) == parent.as_ref()) {
                        nb.sel = i;
                    }
                }
                None => {}
            },
            KeyCode::Char(' ') => match row {
                Some(r) if r.kind == RowKind::Note => self.open_note(&r.path, false),
                Some(r) => {
                    nb.toggle(&r.path);
                }
                None => {}
            },
            KeyCode::Enter => match row {
                Some(r) if r.kind == RowKind::Note => self.open_note(&r.path, true),
                Some(r) => match nb.create_page(&r.path) {
                    Ok((page, created)) => {
                        self.open_note(&page, true);
                        if created {
                            self.msg(Level::Info, format!("-!- created the page for {}", r.label));
                        }
                    }
                    Err(e) => self.msg(Level::Error, format!("-!- {e}")),
                },
                None => self.notes_action_new(false),
            },
            KeyCode::Char('c') => self.run(crate::menu::Action::CollapseNotes),
            KeyCode::Char('n' | 'a') => self.notes_action_new(false),
            KeyCode::Char('f') => self.notes_action_new(true),
            KeyCode::Char('r') | KeyCode::F(2) => self.notes_action_rename(),
            KeyCode::Char('m') => self.notes_action_move(),
            KeyCode::Char('d') | KeyCode::Delete => self.notes_action_delete(),
            KeyCode::Char('/') => {
                let q = nb.filter.clone().unwrap_or_default();
                self.note_prompt(&format!("/notesearch {q}"));
            }
            KeyCode::Char('w') => {
                // Over to the windows list (open documents).
                self.focus = Focus::Sidebar;
                self.sidebar_sel = self.active;
            }
            KeyCode::Char('?') => self.msg(
                Level::Info,
                "notes: ⏎ open  space/→ expand  ← collapse  n new note  f folder  r rename  m move  d delete  / search  c collapse  w open documents",
            ),
            KeyCode::Esc if nb.filter.is_some() => {
                nb.set_filter(None);
                self.msg(Level::Info, "-!- search cleared");
            }
            KeyCode::Esc | KeyCode::Tab => self.focus = Focus::Editor,
            _ => {}
        }
    }

    /// A click on tree row `idx`.
    pub(super) fn notes_click(&mut self, idx: usize) {
        let Some(nb) = self.notes.as_mut() else { return };
        nb.sel = idx.min(nb.rows.len().saturating_sub(1));
        match nb.selected().cloned() {
            Some(r) if r.kind == RowKind::Note => self.open_note(&r.path, true),
            Some(r) => {
                nb.toggle(&r.path);
                self.focus = Focus::Notes;
            }
            None => {}
        }
    }

    /// Handles the note commands. Returns false for other commands.
    pub(super) fn notes_command(&mut self, cmd: &str, rest: &str) -> bool {
        let target = self.note_target.take();
        match cmd {
            "/notes" => match rest {
                "" | "on" => self.focus_notes_section(),
                "off" => self.set_notes_sidebar(false),
                dir => {
                    let p = fileio::absolute(&self.resolve_path(dir));
                    self.settings.notes_dir = (p != notes::default_root()).then_some(p.clone());
                    self.notes = None;
                    self.focus_notes_section();
                    let note = if self.settings.remember_layout {
                        ""
                    } else {
                        " (turn on Options › Settings › Remember … layout & notes to keep it)"
                    };
                    self.msg(Level::Info, format!("-!- notebook: {}{note}", p.display()));
                    self.save_notes_state();
                }
            },
            "/note" | "/notefolder" => {
                if rest.is_empty() {
                    self.msg(Level::Warn, format!("usage: {cmd} Folder/Sub folder/Name"));
                    return true;
                }
                let Some(nb) = self.notebook() else { return true };
                if cmd == "/notefolder" {
                    match nb.create_folder(rest) {
                        Ok(p) => {
                            nb.reveal(&p);
                            let rel = nb.rel(&p);
                            self.msg(Level::Info, format!("-!- new folder {rel}"));
                        }
                        Err(e) => self.msg(Level::Warn, format!("-!- {e}")),
                    }
                    return true;
                }
                match nb.create_note(rest) {
                    Ok((p, created)) => {
                        let rel = nb.rel(&p);
                        self.open_note(&p, true);
                        if created {
                            // Start typing below the title.
                            let d = self.doc_mut();
                            let end = d.end_pos();
                            d.move_to(end, false);
                            self.msg(Level::Info, format!("-!- new note {rel}"));
                        }
                    }
                    Err(e) => self.msg(Level::Warn, format!("-!- {e}")),
                }
            }
            "/noterename" => {
                let Some(p) = target.or_else(|| self.note_subject()) else {
                    self.msg(Level::Warn, "-!- open or select a note first");
                    return true;
                };
                let old = notes::display_name(&p);
                let Some(nb) = self.notebook() else { return true };
                match nb.rename(&p, rest) {
                    Ok(moves) => {
                        let new_path = moves.first().map(|m| m.1.clone()).unwrap_or_default();
                        let new = notes::display_name(&new_path);
                        nb.reveal(&new_path);
                        self.apply_moves(&moves);
                        let n = if old.eq_ignore_ascii_case(&new) { 0 } else { self.relink_all(&old, &new) };
                        let mut m = format!("-!- renamed {old} → {new}");
                        if n > 0 {
                            m.push_str(&format!("; links updated in {n} note(s)"));
                        }
                        self.msg(Level::Info, m);
                    }
                    Err(e) => self.msg(Level::Warn, format!("-!- rename failed: {e}")),
                }
            }
            "/notemove" => {
                let Some(p) = target.or_else(|| self.note_subject()) else {
                    self.msg(Level::Warn, "-!- open or select a note first");
                    return true;
                };
                let Some(nb) = self.notebook() else { return true };
                match nb.move_to(&p, rest) {
                    Ok(moves) => {
                        if let Some((_, to)) = moves.first() {
                            nb.reveal(to);
                            let rel = nb.rel(to);
                            self.apply_moves(&moves);
                            self.msg(Level::Info, format!("-!- moved to {rel}"));
                        }
                    }
                    Err(e) => self.msg(Level::Warn, format!("-!- move failed: {e}")),
                }
            }
            "/notedel" => {
                if let Some(p) = target {
                    self.note_target = Some(p);
                }
                self.notes_action_delete();
            }
            "/notesearch" => {
                self.focus_notes_section();
                let Some(nb) = self.notebook() else { return true };
                nb.set_filter(Some(rest.to_owned()));
                let hits = nb.rows.len();
                let searching = nb.filter.is_some();
                if searching {
                    self.msg(Level::Info, format!("-!- {hits} note(s) match \"{rest}\" (Esc in the tree clears)"));
                }
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use std::fs;

    fn key(c: KeyCode) -> KeyEvent {
        KeyEvent::new(c, KeyModifiers::NONE)
    }

    #[test]
    fn notes_workflow() {
        let root = std::env::temp_dir().join(format!("tk-notes-app-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        // Resolve the temp folder like the editor does (macOS /private/var,
        // Windows long names).
        fs::create_dir_all(&root).unwrap();
        let root = fileio::absolute(&root);
        let mut app = App::new(&[]);
        app.execute(&format!("/notes {}", root.display()));
        assert!(app.settings.notes_sidebar && root.is_dir());
        assert_eq!(app.focus, Focus::Notes);

        // Create nested notes; the new note opens ready for typing.
        app.execute("/note Story/Characters/Character 1");
        let c1 = root.join("Story/Characters/Character 1.md");
        assert!(c1.is_file());
        assert_eq!(app.doc().path.as_deref(), Some(c1.as_path()));
        assert_eq!(app.focus, Focus::Editor);
        app.doc_mut().insert_text("Lives in [[The City]].");
        app.run(crate::menu::Action::Save);

        // Following a link to a missing note creates it beside this one.
        app.doc_mut().move_to(crate::document::Pos::new(2, 12), false);
        app.follow_link();
        let city = root.join("Story/Characters/The City.md");
        assert_eq!(app.doc().path.as_deref(), Some(city.as_path()));

        // Rename updates the open tab and links in other notes, including
        // an open note with unsaved changes (edited in its tab).
        app.switch_to(0);
        let end = app.doc().end_pos();
        app.doc_mut().move_to(end, false);
        app.doc_mut().insert_text(" ");
        let c1_tab = app.active;
        app.open_note(&city, true);
        app.execute("/noterename Old Town");
        assert!(app.docs[c1_tab].full_text().contains("[[Old Town]]"));
        app.switch_to(c1_tab);
        app.run(crate::menu::Action::Save);
        app.open_note(&root.join("Story/Characters/Old Town.md"), true);
        let town = root.join("Story/Characters/Old Town.md");
        assert!(town.is_file() && !city.exists());
        assert_eq!(app.doc().name, "Old Town.md");
        assert!(fs::read_to_string(&c1).unwrap().contains("[[Old Town]]"));

        // Move it to its own folder, then delete it to the trash.
        app.execute("/notemove Story/Places");
        let moved = root.join("Story/Places/Old Town.md");
        assert!(moved.is_file());
        assert_eq!(app.doc().path.as_deref(), Some(moved.as_path()));
        app.execute("/notedel");
        assert!(matches!(app.overlay, Some(Overlay::Confirm(_))));
        app.handle_key(key(KeyCode::Char('y')));
        assert!(!moved.exists() && root.join(".trash/Story/Places/Old Town.md").is_file());
        assert!(app.docs.iter().all(|d| d.path.as_deref() != Some(moved.as_path())), "its tab was closed");

        // The tree: Enter on a folder opens (creating) its page.
        app.focus = Focus::Notes;
        let nb = app.notes.as_mut().unwrap();
        nb.refresh();
        let story = nb.rows.iter().position(|r| r.label == "Story").unwrap();
        nb.sel = story;
        app.handle_key(key(KeyCode::Enter));
        assert_eq!(app.doc().path.as_deref(), Some(root.join("Story/Story.md").as_path()));

        // Search filters the tree to matching notes.
        app.execute("/notesearch old town");
        let nb = app.notes.as_ref().unwrap();
        assert_eq!(nb.rows.len(), 1);
        assert_eq!(nb.rows[0].label, "Character 1 · Story/Characters");
        app.handle_key(key(KeyCode::Esc));
        assert!(app.notes.as_ref().unwrap().filter.is_none());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn notes_are_a_separate_sidebar_section() {
        use ratatui::backend::TestBackend;
        let root = std::env::temp_dir().join(format!("tk-notes-section-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("Story/Characters")).unwrap();
        fs::write(root.join("Story/Characters/Hero.md"), "# Hero\n").unwrap();
        fs::write(root.join("Ideas.md"), "# Ideas\n").unwrap();
        let mut app = App::new(&[]);
        app.settings.notes_dir = Some(root.clone());
        let mut term = ratatui::Terminal::new(TestBackend::new(100, 24)).unwrap();
        let mut screen = |app: &mut App| {
            term.draw(|f| crate::ui::draw(f, app)).unwrap();
            let b = term.backend().buffer().clone();
            (0..24).map(|y| (0..30).map(|x| b[(x, y)].symbol().to_owned()).collect::<String>()).collect::<Vec<_>>()
        };
        let alt_n = KeyEvent::new(KeyCode::Char('n'), KeyModifiers::ALT);

        // Before the notebook is opened: just a heading under the windows list.
        let lines = screen(&mut app);
        assert!(lines.iter().any(|l| l.contains("windows")) && lines.iter().any(|l| l.contains("M-n: open notebook")));

        // Alt-N jumps into the notes section; the tree starts collapsed.
        app.handle_key(alt_n);
        assert_eq!(app.focus, Focus::Notes);
        let lines = screen(&mut app);
        assert!(lines.iter().any(|l| l.contains("▸ Story")), "{lines:#?}");
        assert!(!lines.iter().any(|l| l.contains("Hero")), "folders start collapsed");
        assert!(lines.iter().any(|l| l.contains("untitled")), "the windows list stays visible");

        // Alt-N again: back to the text. F6: the windows list.
        app.handle_key(alt_n);
        assert_eq!(app.focus, Focus::Editor);
        app.handle_key(KeyEvent::new(KeyCode::F(6), KeyModifiers::NONE));
        assert_eq!(app.focus, Focus::Sidebar);

        // Clicking a note in the notes section opens it as a normal tab.
        let &(y, _) = app.layout.notes_rows.iter().find(|(_, i)| app.notes.as_ref().unwrap().rows[*i].label == "Ideas").unwrap();
        let click = MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: 3, row: y, modifiers: KeyModifiers::NONE };
        app.handle_mouse(click);
        assert_eq!(app.doc().name, "Ideas.md");
        assert_eq!(app.focus, Focus::Editor);
        let lines = screen(&mut app);
        assert!(lines.iter().any(|l| l.contains("Ideas.md")), "listed under windows too");
        let _ = fs::remove_dir_all(&root);
    }


    #[test]
    fn sections_collapse_and_expand() {
        use ratatui::backend::TestBackend;
        let root = std::env::temp_dir().join(format!("tk-notes-fold-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("Story")).unwrap();
        fs::write(root.join("Ideas.md"), "# Ideas\n").unwrap();
        let mut app = App::new(&[]);
        app.settings.notes_dir = Some(root.clone());
        app.focus_notes_section();
        let mut term = ratatui::Terminal::new(TestBackend::new(100, 24)).unwrap();
        let mut screen = |app: &mut App| {
            term.draw(|f| crate::ui::draw(f, app)).unwrap();
            let b = term.backend().buffer().clone();
            (0..24).map(|y| (0..30).map(|x| b[(x, y)].symbol().to_owned()).collect::<String>()).collect::<Vec<_>>()
        };
        let key = |c| KeyEvent::new(c, KeyModifiers::NONE);
        let lines = screen(&mut app);
        assert!(lines.iter().any(|l| l.contains("▾ windows")) && lines.iter().any(|l| l.contains("▾ notes")));

        // Clicking the windows heading folds it to one line (with a count).
        let y = app.layout.windows_heading.unwrap();
        app.handle_mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: 3, row: y, modifiers: KeyModifiers::NONE });
        assert!(app.settings.windows_collapsed);
        let lines = screen(&mut app);
        assert!(lines.iter().any(|l| l.contains("▸ windows (1)")));
        assert!(!lines[1..22].iter().any(|l| l.contains("1.#untitled")), "its rows are hidden");
        assert!(app.layout.sidebar_rows.is_empty());
        assert_eq!(app.layout.notes_heading, Some(app.layout.windows_heading.unwrap() + 1), "notes move up");

        // `c` in the notes section folds it too; both can be folded.
        app.focus = Focus::Notes;
        app.handle_key(key(KeyCode::Char('c')));
        assert!(app.settings.notes_collapsed);
        let lines = screen(&mut app);
        assert!(lines.iter().any(|l| l.contains("▸ notes")) && !lines.iter().any(|l| l.contains("Ideas")));
        // While folded, Enter unfolds instead of opening anything.
        app.handle_key(key(KeyCode::Enter));
        assert!(!app.settings.notes_collapsed);
        assert_eq!(app.docs.len(), 1);

        // F6 unfolds the windows list it jumps to; Alt-N likewise the notes.
        app.handle_key(key(KeyCode::Char('c')));
        app.handle_key(key(KeyCode::Esc));
        app.handle_key(key(KeyCode::F(6)));
        assert!(!app.settings.windows_collapsed && app.focus == Focus::Sidebar);
        app.handle_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::ALT));
        assert!(!app.settings.notes_collapsed && app.focus == Focus::Notes);
        let _ = fs::remove_dir_all(&root);
    }

}
