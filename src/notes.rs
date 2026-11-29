//! Notes mode: a notebook folder of Markdown files shown as a tree.
//!
//! Every note is an ordinary `.md` file and every branch is a folder, so a
//! notebook can also be opened by other Markdown note apps:
//!
//! ```text
//! Notes/
//!   Story/
//!     Story.md            the "Story" branch's own page
//!     Characters/
//!       Character 1.md
//! ```
//!
//! A file named after its folder (`Story/Story.md`) is that folder's page:
//! it is not listed separately, and opening the folder opens it.
//! Deleted notes are moved to a `.trash` folder inside the notebook.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// File extensions treated as notes.
const NOTE_EXTS: &[&str] = &["md", "markdown"];
/// Hidden folder that receives deleted notes.
pub const TRASH: &str = ".trash";
/// Characters not allowed in note and folder names: path separators, the
/// link syntax (`[[name|alias#heading]]`) and names Windows can't store.
const BAD_CHARS: &[char] = &['/', '\\', '|', '#', '[', ']', ':', '*', '?', '"', '<', '>'];
/// Notes larger than this are not searched.
const SEARCH_LIMIT: u64 = 4 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    /// `page`: the folder has its own page (`Folder/Folder.md`).
    Folder { open: bool, page: bool },
    Note,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub path: PathBuf,
    pub depth: usize,
    pub kind: RowKind,
    pub label: String,
}

pub struct Notebook {
    pub root: PathBuf,
    /// Expanded folders, relative to the root with `/` separators.
    pub expanded: BTreeSet<String>,
    pub rows: Vec<Row>,
    pub sel: usize,
    /// Search text; while set, the tree lists only matching notes.
    pub filter: Option<String>,
}

/// The default notebook folder: ~/Documents/Notes, or ~/Notes when there is
/// no Documents folder.
pub fn default_root() -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    let docs = home.join("Documents");
    if docs.is_dir() { docs.join("Notes") } else { home.join("Notes") }
}

pub fn is_note(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| NOTE_EXTS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

fn hidden(name: &str) -> bool {
    name.starts_with('.')
}

/// The name shown for a note or folder (file name without `.md`).
pub fn display_name(p: &Path) -> String {
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if p.is_dir() || !is_note(p) {
        return name;
    }
    p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or(name)
}

/// The page file of folder `dir` (`dir/<dir name>.md`).
pub fn folder_page(dir: &Path) -> PathBuf {
    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    dir.join(format!("{name}.md"))
}

/// Whether `p` is the page of the folder that holds it.
fn is_folder_page(p: &Path) -> bool {
    match (p.parent().and_then(Path::file_name), p.file_stem()) {
        (Some(dir), Some(stem)) => is_note(p) && dir == stem,
        _ => false,
    }
}

/// Checks a single note or folder name typed by the user.
pub fn check_name(name: &str) -> Result<(), String> {
    let n = name.trim();
    if n.is_empty() {
        return Err("the name is empty".into());
    }
    if hidden(n) {
        return Err("names can't start with a dot".into());
    }
    if let Some(c) = n.chars().find(|c| BAD_CHARS.contains(c) || c.is_control()) {
        return Err(format!("names can't contain '{c}'"));
    }
    Ok(())
}

/// Ensures a note path ends in `.md`.
fn with_md(p: PathBuf) -> PathBuf {
    if is_note(&p) {
        p
    } else {
        let mut s = p.into_os_string();
        s.push(".md");
        PathBuf::from(s)
    }
}

/// The note or path named by a `[[wiki link]]` or `[text](file.md)` link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Wiki(String),
    File(String),
}

/// Finds the link under char column `col` of `line`.
pub fn link_at(line: &str, col: usize) -> Option<Link> {
    let chars: Vec<char> = line.chars().collect();
    let at = |i: usize, s: &str| s.chars().enumerate().all(|(k, c)| chars.get(i + k) == Some(&c));
    let mut i = 0;
    while i < chars.len() {
        if at(i, "[[") {
            if let Some(end) = (i + 2..chars.len()).find(|&j| at(j, "]]")) {
                if (i..end + 2).contains(&col) {
                    let inner: String = chars[i + 2..end].iter().collect();
                    return Some(Link::Wiki(inner));
                }
                i = end + 2;
                continue;
            }
        }
        if chars[i] == '[' {
            if let Some(close) = (i + 1..chars.len()).find(|&j| chars[j] == ']') {
                if chars.get(close + 1) == Some(&'(') {
                    if let Some(paren) = (close + 2..chars.len()).find(|&j| chars[j] == ')') {
                        if (i..=paren).contains(&col) {
                            let url: String = chars[close + 2..paren].iter().collect();
                            let url = url.split_whitespace().next().unwrap_or("").trim_matches(['<', '>']).to_owned();
                            if url.contains("://") || url.starts_with("mailto:") || url.starts_with('#') {
                                return None;
                            }
                            let file = url.split('#').next().unwrap_or("").replace("%20", " ");
                            return (!file.is_empty()).then_some(Link::File(file));
                        }
                        i = paren + 1;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    None
}

/// The note-name part of a wiki link target: `Name|alias` and `Name#heading`
/// both name `Name`.
pub fn link_target(inner: &str) -> &str {
    inner.split(['|', '#']).next().unwrap_or("").trim()
}

/// Rewrites `[[old]]` links (also `[[old|…]]`, `[[old#…]]` and path forms
/// ending in `/old`) to point at `new`. Returns None when nothing changed.
pub fn relink(text: &str, old: &str, new: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut changed = false;
    while let Some(start) = rest.find("[[") {
        out.push_str(&rest[..start + 2]);
        rest = &rest[start + 2..];
        let Some(end) = rest.find("]]").filter(|&e| !rest[..e].contains('\n')) else { continue };
        let inner = &rest[..end];
        let cut = inner.find(['|', '#']).unwrap_or(inner.len());
        let target = inner[..cut].trim();
        let (dir, name) = match target.rfind('/') {
            Some(k) => (&target[..=k], &target[k + 1..]),
            None => ("", target),
        };
        if name.eq_ignore_ascii_case(old) {
            out.push_str(dir);
            out.push_str(new);
            out.push_str(&inner[cut..]);
            changed = true;
        } else {
            out.push_str(inner);
        }
        out.push_str("]]");
        rest = &rest[end + 2..];
    }
    out.push_str(rest);
    changed.then_some(out)
}

/// A path change made by renaming, moving or deleting: open tabs whose file
/// is `from` (or inside it) now live under `to`.
pub type Moved = (PathBuf, PathBuf);

/// Applies `moves` (in order) to `path`.
pub fn remap(path: &Path, moves: &[Moved]) -> Option<PathBuf> {
    let mut p = path.to_path_buf();
    let mut hit = false;
    for (from, to) in moves {
        if let Ok(tail) = p.strip_prefix(from) {
            p = if tail.as_os_str().is_empty() { to.clone() } else { to.join(tail) };
            hit = true;
        }
    }
    hit.then_some(p)
}

impl Notebook {
    pub fn new(root: PathBuf, expanded: impl IntoIterator<Item = String>) -> Self {
        Self { root, expanded: expanded.into_iter().collect(), rows: Vec::new(), sel: 0, filter: None }
    }

    /// Creates the notebook folder if needed.
    pub fn ensure_root(&self) -> Result<(), String> {
        fs::create_dir_all(&self.root).map_err(|e| format!("{}: {e}", self.root.display()))
    }

    /// Path of `p` relative to the root, with `/` separators.
    pub fn rel(&self, p: &Path) -> String {
        let r = p.strip_prefix(&self.root).unwrap_or(p);
        r.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
    }

    pub fn contains(&self, p: &Path) -> bool {
        p.starts_with(&self.root) && !p.starts_with(self.root.join(TRASH))
    }

    pub fn selected(&self) -> Option<&Row> {
        self.rows.get(self.sel)
    }

    /// Rebuilds the visible rows, keeping the selection on the same item.
    pub fn refresh(&mut self) {
        let keep = self.selected().map(|r| r.path.clone());
        self.rows.clear();
        match self.filter.clone() {
            Some(q) => self.build_search(&q),
            None => {
                let root = self.root.clone();
                self.build(&root, 0);
            }
        }
        if let Some(k) = keep {
            if let Some(i) = self.rows.iter().position(|r| r.path == k) {
                self.sel = i;
            }
        }
        self.sel = self.sel.min(self.rows.len().saturating_sub(1));
    }

    /// Sorted (folders, notes) directly inside `dir`, without hidden files
    /// and the folder's own page.
    fn entries(&self, dir: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let (mut dirs, mut notes) = (Vec::new(), Vec::new());
        let Ok(rd) = fs::read_dir(dir) else { return (dirs, notes) };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if hidden(&name) {
                continue;
            }
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else if is_note(&p) && !(dir != self.root && is_folder_page(&p)) {
                notes.push(p);
            }
        }
        let key = |p: &PathBuf| display_name(p).to_lowercase();
        dirs.sort_by_key(key);
        notes.sort_by_key(key);
        (dirs, notes)
    }

    fn build(&mut self, dir: &Path, depth: usize) {
        let (dirs, notes) = self.entries(dir);
        for d in dirs {
            let open = self.expanded.contains(&self.rel(&d));
            let page = folder_page(&d).is_file();
            self.rows.push(Row { label: display_name(&d), path: d.clone(), depth, kind: RowKind::Folder { open, page } });
            if open {
                self.build(&d, depth + 1);
            }
        }
        for n in notes {
            self.rows.push(Row { label: display_name(&n), path: n, depth, kind: RowKind::Note });
        }
    }

    /// Every note in the notebook (outside the trash).
    pub fn all_notes(&self) -> Vec<PathBuf> {
        fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
            let Ok(rd) = fs::read_dir(dir) else { return };
            let mut items: Vec<PathBuf> = rd
                .flatten()
                .filter(|e| !hidden(&e.file_name().to_string_lossy()))
                .map(|e| e.path())
                .collect();
            items.sort();
            for p in items {
                if p.is_dir() {
                    walk(&p, out);
                } else if is_note(&p) {
                    out.push(p);
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.root, &mut out);
        out
    }

    fn build_search(&mut self, q: &str) {
        let q = q.to_lowercase();
        for p in self.all_notes() {
            let name_hit = self.rel(&p).to_lowercase().contains(&q);
            let body_hit = !name_hit
                && fs::metadata(&p).is_ok_and(|m| m.len() <= SEARCH_LIMIT)
                && fs::read_to_string(&p).is_ok_and(|t| t.to_lowercase().contains(&q));
            if name_hit || body_hit {
                // The name first, so it survives truncation; then its folder.
                let folder = p.parent().map(|d| self.rel(d)).unwrap_or_default();
                let name = display_name(&p);
                let label = if folder.is_empty() { name } else { format!("{name} · {folder}") };
                self.rows.push(Row { path: p, depth: 0, kind: RowKind::Note, label });
            }
        }
    }

    pub fn set_filter(&mut self, q: Option<String>) {
        self.filter = q.filter(|s| !s.trim().is_empty());
        self.sel = 0;
        self.refresh();
    }

    /// Expands or collapses folder `dir`. Returns the new state.
    pub fn toggle(&mut self, dir: &Path) -> bool {
        let rel = self.rel(dir);
        let open = if self.expanded.remove(&rel) {
            false
        } else {
            self.expanded.insert(rel);
            true
        };
        self.refresh();
        open
    }

    pub fn set_open(&mut self, dir: &Path, open: bool) {
        let rel = self.rel(dir);
        if open { self.expanded.insert(rel) } else { self.expanded.remove(&rel) };
        self.refresh();
    }

    /// Expands the folders leading to `p` and selects it (a folder's page
    /// selects the folder).
    pub fn reveal(&mut self, p: &Path) {
        if !self.contains(p) {
            return;
        }
        let target = if is_folder_page(p) && p.parent() != Some(self.root.as_path()) {
            p.parent().map(Path::to_path_buf).unwrap_or_default()
        } else {
            p.to_path_buf()
        };
        let mut dir = target.parent();
        while let Some(d) = dir.filter(|d| d.starts_with(&self.root) && *d != self.root) {
            self.expanded.insert(self.rel(d));
            dir = d.parent();
        }
        if self.filter.is_some() {
            self.filter = None;
        }
        self.refresh();
        if let Some(i) = self.rows.iter().position(|r| r.path == target) {
            self.sel = i;
        }
    }

    /// The folder new notes go into: the selected folder, or the folder
    /// holding the selected note.
    pub fn target_folder(&self) -> PathBuf {
        match self.selected() {
            Some(Row { kind: RowKind::Folder { .. }, path, .. }) => path.clone(),
            Some(r) => r.path.parent().map(Path::to_path_buf).unwrap_or_else(|| self.root.clone()),
            None => self.root.clone(),
        }
    }

    /// A path typed by the user, relative to the notebook. Rejects anything
    /// that would leave the notebook.
    pub fn resolve(&self, rel: &str) -> Result<PathBuf, String> {
        let rel = rel.trim().trim_matches('/');
        let mut p = self.root.clone();
        for part in Path::new(rel).components() {
            match part {
                Component::Normal(n) => {
                    let n = n.to_string_lossy();
                    check_name(&n).map_err(|e| format!("\"{n}\": {e}"))?;
                    p.push(n.trim());
                }
                Component::CurDir => {}
                _ => return Err("use a path inside the notebook, like Story/Characters/Character 1".into()),
            }
        }
        Ok(p)
    }

    /// Creates the note at `rel` (adding `.md`) with a title heading, unless
    /// it exists. Returns its path and whether it was created.
    pub fn create_note(&mut self, rel: &str) -> Result<(PathBuf, bool), String> {
        let p = self.resolve(rel)?;
        if p == self.root {
            return Err("give the note a name".into());
        }
        if p.is_dir() {
            return self.create_page(&p);
        }
        let p = with_md(p);
        if p.exists() {
            return Ok((p, false));
        }
        write_new(&p)?;
        Ok((p, true))
    }

    /// Creates the page of folder `dir` if it doesn't exist.
    pub fn create_page(&mut self, dir: &Path) -> Result<(PathBuf, bool), String> {
        let p = folder_page(dir);
        if p.exists() {
            return Ok((p, false));
        }
        write_new(&p)?;
        Ok((p, true))
    }

    pub fn create_folder(&mut self, rel: &str) -> Result<PathBuf, String> {
        let p = self.resolve(rel)?;
        if p == self.root {
            return Err("give the folder a name".into());
        }
        if p.exists() {
            return Err(format!("{} already exists", self.rel(&p)));
        }
        fs::create_dir_all(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        Ok(p)
    }

    /// Renames a note or folder (a folder's page is renamed with it).
    pub fn rename(&mut self, path: &Path, new_name: &str) -> Result<Vec<Moved>, String> {
        check_name(new_name)?;
        let new_name = new_name.trim().trim_end_matches(".md");
        let parent = path.parent().ok_or("can't rename the notebook itself")?;
        let mut moves = Vec::new();
        if path.is_dir() {
            let dest = parent.join(new_name);
            move_path(path, &dest)?;
            moves.push((path.to_path_buf(), dest.clone()));
            let old_page = dest.join(format!("{}.md", display_name(path)));
            if old_page.is_file() {
                let new_page = folder_page(&dest);
                move_path(&old_page, &new_page)?;
                moves.push((old_page, new_page));
            }
        } else {
            let dest = parent.join(format!("{new_name}.md"));
            move_path(path, &dest)?;
            moves.push((path.to_path_buf(), dest));
        }
        self.remap_expanded(&moves);
        Ok(moves)
    }

    /// Moves a note or folder into folder `dest_rel` ("" = the top level).
    pub fn move_to(&mut self, path: &Path, dest_rel: &str) -> Result<Vec<Moved>, String> {
        let dest_dir = self.resolve(dest_rel)?;
        if dest_dir.starts_with(path) {
            return Err("can't move a folder into itself".into());
        }
        fs::create_dir_all(&dest_dir).map_err(|e| format!("{}: {e}", dest_dir.display()))?;
        let name = path.file_name().ok_or("nothing to move")?;
        let dest = dest_dir.join(name);
        if dest == path {
            return Ok(Vec::new());
        }
        move_path(path, &dest)?;
        let moves = vec![(path.to_path_buf(), dest)];
        self.remap_expanded(&moves);
        Ok(moves)
    }

    /// Moves a note or folder into the notebook's `.trash` folder.
    pub fn trash(&mut self, path: &Path) -> Result<PathBuf, String> {
        let rel = path.strip_prefix(&self.root).map_err(|_| "not in the notebook")?;
        let mut dest = self.root.join(TRASH).join(rel);
        let mut n = 2;
        while dest.exists() {
            let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
            dest.set_file_name(format!("{stem} ({n}){ext}"));
            n += 1;
        }
        if let Some(d) = dest.parent() {
            fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
        move_path(path, &dest)?;
        self.expanded.retain(|r| !self.root.join(r).starts_with(path));
        Ok(dest)
    }

    fn remap_expanded(&mut self, moves: &[Moved]) {
        let old: Vec<String> = self.expanded.iter().cloned().collect();
        self.expanded = old
            .into_iter()
            .map(|r| {
                let abs = self.root.join(&r);
                remap(&abs, moves).map_or(r, |p| self.rel(&p))
            })
            .collect();
    }

    /// The note a link points to, if it exists. `from` is the note holding
    /// the link: names are looked up next to it first, then anywhere.
    pub fn find_link(&self, link: &Link, from: Option<&Path>) -> Option<PathBuf> {
        let here = from.and_then(Path::parent).map(Path::to_path_buf).unwrap_or_else(|| self.root.clone());
        match link {
            Link::File(f) => {
                let p = here.join(f);
                (p.is_file()).then_some(p)
            }
            Link::Wiki(inner) => {
                let target = link_target(inner);
                if target.is_empty() {
                    return None;
                }
                if target.contains('/') {
                    let p = self.resolve(target).ok()?;
                    let note = with_md(p.clone());
                    return if note.is_file() {
                        Some(note)
                    } else if p.is_dir() {
                        Some(folder_page(&p))
                    } else {
                        None
                    };
                }
                let wanted = target.to_lowercase();
                let named = |p: &Path| display_name(p).to_lowercase() == wanted;
                let mut found: Vec<PathBuf> = self.all_notes().into_iter().filter(|p| named(p)).collect();
                // A folder with that name counts as its page.
                if found.is_empty() {
                    found = self.all_folders().into_iter().filter(|d| named(d)).map(|d| folder_page(&d)).collect();
                }
                // Prefer the note beside the current one, then the shallowest.
                found.sort_by_key(|p| (!p.starts_with(&here), p.components().count()));
                found.into_iter().next()
            }
        }
    }

    fn all_folders(&self) -> Vec<PathBuf> {
        fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
            let Ok(rd) = fs::read_dir(dir) else { return };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() && !hidden(&e.file_name().to_string_lossy()) {
                    out.push(p.clone());
                    walk(&p, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.root, &mut out);
        out
    }

    /// Where a link to a missing note is created: next to the current note
    /// (a path form is taken from the notebook's top level).
    pub fn new_link_path(&self, link: &Link, from: Option<&Path>) -> Result<PathBuf, String> {
        let here = from.and_then(Path::parent).filter(|d| d.starts_with(&self.root)).unwrap_or(&self.root);
        match link {
            // A file link is relative to the note that holds it.
            Link::File(f) => Ok(with_md(from.and_then(Path::parent).unwrap_or(here).join(f))),
            Link::Wiki(inner) => {
                let target = link_target(inner);
                if target.contains('/') {
                    Ok(with_md(self.resolve(target)?))
                } else {
                    check_name(target)?;
                    Ok(with_md(here.join(target)))
                }
            }
        }
    }
}

/// Writes a new note with a title heading, creating its folders.
pub fn write_new(p: &Path) -> Result<(), String> {
    if let Some(d) = p.parent() {
        fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let title = display_name(p);
    fs::write(p, format!("# {title}\n\n")).map_err(|e| format!("{}: {e}", p.display()))
}

/// Renames `from` to `to`, refusing to replace anything. Changing only the
/// letter case of a name works on case-insensitive file systems too.
fn move_path(from: &Path, to: &Path) -> Result<(), String> {
    let case_only = from.parent() == to.parent()
        && from.file_name().map(|n| n.to_string_lossy().to_lowercase()) == to.file_name().map(|n| n.to_string_lossy().to_lowercase());
    if to.exists() && !case_only {
        return Err(format!("{} already exists", to.display()));
    }
    if case_only && from != to {
        let tmp = to.with_file_name(format!(".tk-rename-{}", std::process::id()));
        fs::rename(from, &tmp).map_err(|e| format!("{}: {e}", from.display()))?;
        return fs::rename(&tmp, to).map_err(|e| format!("{}: {e}", to.display()));
    }
    fs::rename(from, to).map_err(|e| format!("{}: {e}", from.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_book(tag: &str) -> Notebook {
        let root = std::env::temp_dir().join(format!("tk-notes-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let nb = Notebook::new(root, []);
        nb.ensure_root().unwrap();
        nb
    }

    fn labels(nb: &Notebook) -> Vec<String> {
        nb.rows.iter().map(|r| format!("{}{}", "  ".repeat(r.depth), r.label)).collect()
    }

    #[test]
    fn tree_pages_and_ops() {
        let mut nb = temp_book("tree");
        let (c1, created) = nb.create_note("Story/Characters/Character 1").unwrap();
        assert!(created && c1.ends_with("Story/Characters/Character 1.md"));
        assert!(fs::read_to_string(&c1).unwrap().starts_with("# Character 1"));
        let (page, _) = nb.create_note("Story").unwrap();
        assert_eq!(page, nb.root.join("Story/Story.md"), "a folder name opens its page");
        nb.create_note("Ideas").unwrap();
        nb.refresh();
        assert_eq!(labels(&nb), ["Story", "Ideas"], "collapsed; the folder page is not listed");
        nb.reveal(&c1);
        assert_eq!(labels(&nb), ["Story", "  Characters", "    Character 1", "Ideas"]);
        assert_eq!(nb.selected().unwrap().path, c1);
        assert!(matches!(nb.rows[0].kind, RowKind::Folder { open: true, page: true }));
        assert_eq!(nb.target_folder(), nb.root.join("Story/Characters"));

        // Rename a folder: its page follows and stays expanded.
        let moves = nb.rename(&nb.root.join("Story"), "Saga").unwrap();
        assert!(nb.root.join("Saga/Saga.md").is_file());
        assert_eq!(remap(&page, &moves).unwrap(), nb.root.join("Saga/Saga.md"));
        assert_eq!(remap(&c1, &moves).unwrap(), nb.root.join("Saga/Characters/Character 1.md"));
        nb.refresh();
        assert_eq!(labels(&nb)[..3], ["Saga", "  Characters", "    Character 1"]);

        // Move, then trash (twice, to check name clashes in the trash).
        let ideas = nb.root.join("Ideas.md");
        nb.move_to(&ideas, "Saga").unwrap();
        assert!(nb.root.join("Saga/Ideas.md").is_file());
        assert!(nb.move_to(&nb.root.join("Saga"), "Saga/Characters").is_err());
        let t1 = nb.trash(&nb.root.join("Saga/Ideas.md")).unwrap();
        nb.create_note("Saga/Ideas").unwrap();
        let t2 = nb.trash(&nb.root.join("Saga/Ideas.md")).unwrap();
        assert!(t1.is_file() && t2.is_file() && t1 != t2);
        assert!(nb.all_notes().iter().all(|p| !p.starts_with(nb.root.join(TRASH))));

        // Search lists matches by name or content.
        fs::write(nb.root.join("Saga/Characters/Character 1.md"), "# Character 1\nHas a red scarf.\n").unwrap();
        nb.set_filter(Some("SCARF".into()));
        assert_eq!(labels(&nb), ["Character 1 · Saga/Characters"]);
        nb.set_filter(None);

        assert!(nb.resolve("../outside").is_err());
        assert!(nb.create_note("a|b").is_err());
        let _ = fs::remove_dir_all(&nb.root);
    }

    #[test]
    fn links() {
        let mut nb = temp_book("links");
        let (c1, _) = nb.create_note("Story/Characters/Character 1").unwrap();
        let (city, _) = nb.create_note("Story/Places/The City").unwrap();
        let story = nb.create_folder("Story/Lore").unwrap();
        let from = Some(c1.as_path());
        let line = "Lives in [[the city|home]], see [notes](../Places/The%20City.md) and [[Lore]].";
        let at = |s: &str| line.find(s).unwrap() + 2;
        assert_eq!(link_at(line, at("the city")), Some(Link::Wiki("the city|home".into())));
        assert_eq!(nb.find_link(&link_at(line, at("the city")).unwrap(), from), Some(city.clone()));
        assert_eq!(nb.find_link(&link_at(line, at("notes")).unwrap(), from), Some(nb.root.join("Story/Characters/../Places/The City.md")));
        assert_eq!(nb.find_link(&link_at(line, at("Lore")).unwrap(), from), Some(folder_page(&story)));
        assert_eq!(link_at(line, 0), None);
        assert_eq!(link_at("[site](https://example.com)", 2), None);
        let missing = Link::Wiki("Character 2".into());
        assert_eq!(nb.find_link(&missing, from), None);
        assert_eq!(nb.new_link_path(&missing, from).unwrap(), nb.root.join("Story/Characters/Character 2.md"));

        assert_eq!(
            relink("[[City]] [[city|x]] [[Story/City#Top]] [[Citys]]", "city", "Town").as_deref(),
            Some("[[Town]] [[Town|x]] [[Story/Town#Top]] [[Citys]]")
        );
        assert_eq!(relink("no links [[ here", "a", "b"), None);
        let _ = fs::remove_dir_all(&nb.root);
    }
}
