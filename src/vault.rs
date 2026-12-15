// Local paths are display names. The sync layer still owns wire identities.
use super::*;

#[derive(Default)]
pub struct Vault {
    pub dir: String,
    pub folders: Vec<String>,
    pub filter: String,
    pub scroll: usize,
    pub trail: Vec<(String, usize)>,
    pub reader: markdown::Reader,
    pub editor: mdedit::Editor,
    pub level: i8,
}
pub fn leaf(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
pub fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |t| t.0)
}
pub fn title(path: &str) -> &str {
    let s = leaf(path);
    if s.to_ascii_lowercase().ends_with(".md") {
        &s[..s.len() - 3]
    } else {
        s
    }
}
fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.into()
    } else {
        format!("{dir}/{name}")
    }
}
pub fn path(rel: &str) -> R<PathBuf> {
    if notes().is_symlink() || layout::archive(rel) || rel.split('/').count() > 17 {
        return Err("Outside the active vault".into());
    }
    layout::check(&notes(), rel)?;
    Ok(notes().join(rel))
}
fn matches_file(map: &layout::Layout, rel: &str) -> bool {
    let lower = rel.to_ascii_lowercase();
    lower.ends_with(".md") || (lower.ends_with(".svg") && !map.known(rel))
}
impl App {
    pub fn vault_list(&mut self) -> R<()> {
        self.vault.folders.clear();
        self.files.clear();
        self.layout = layout::Layout::load()?;
        if notes().is_symlink() {
            return Err("Choose a local vault folder".into());
        }
        while !self.vault.dir.is_empty() && !path(&self.vault.dir)?.is_dir() {
            self.vault.dir = parent(&self.vault.dir).into();
        }
        if self.vault.filter.is_empty() {
            let dir = &self.vault.dir;
            for entry in fs::read_dir(notes().join(dir))? {
                let entry = entry?;
                let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                if !dav::safe(&name) {
                    continue;
                }
                let rel = join(dir, &name);
                if layout::archive(&rel) || rel.len() > 1000 {
                    continue;
                }
                let ty = entry.file_type()?;
                if ty.is_dir() {
                    // Don't present an empty Archive or a directory of generated
                    // preview files as another set of user notes.
                    if (rel == "Archive" || (name == "Pages" && dir.starts_with("Folio/")))
                        && !fs::read_dir(entry.path())?.flatten().any(|e| {
                            let leaf = e.file_name().to_string_lossy().into_owned();
                            let f = join(&rel, &leaf);
                            dav::safe(&leaf)
                                && !layout::archive(&f)
                                && !self.layout.known(&f)
                                && !e.path().is_symlink()
                        })
                    {
                        continue;
                    }
                    self.vault.folders.push(rel);
                } else if ty.is_file() && matches_file(&self.layout, &rel) {
                    self.files.push(rel)
                }
            }
        } else {
            let base = notes();
            walk(&base, &base, &mut self.files, 0);
            self.files.retain(|f| {
                matches_file(&self.layout, f) && f.to_lowercase().contains(&self.vault.filter)
            });
        }
        self.vault.folders.sort_by_cached_key(|s| s.to_lowercase());
        self.files.sort_by_cached_key(|s| s.to_lowercase());
        Ok(())
    }
    pub fn vault_action(&mut self, cmd: &str) -> R<bool> {
        if self.menu == "vault" {
            if let Some(idx) = cmd.strip_prefix("folderOpen:") {
                self.vault.dir = self
                    .vault
                    .folders
                    .get(idx.parse::<usize>()?)
                    .ok_or("Open the folder again")?
                    .clone();
                self.show("vault");
            } else {
                match cmd {
                    "vaultUp" => {
                        if !self.vault.filter.is_empty() {
                            self.vault.filter.clear()
                        } else {
                            self.vault.dir = parent(&self.vault.dir).into()
                        }
                        self.show("vault")
                    }
                    "vaultRoot" => {
                        self.vault.dir.clear();
                        self.vault.filter.clear();
                        self.show("vault")
                    }
                    "vaultSearch" => self.edit(
                        "vaultSearch",
                        "Find a note by name or folder",
                        &self.vault.filter.clone(),
                    ),
                    "newFolder" => self.edit("newFolder", "New folder", ""),
                    "newmd" => self.edit("newmd", "New Markdown note", ""),
                    _ => return Ok(false),
                }
            }
            return Ok(true);
        }
        if self.menu == "edit"
            && cmd == "close"
            && matches!(
                self.entry.mode.as_str(),
                "newFolder" | "newmd" | "vaultSearch"
            )
        {
            self.show("vault");
            return Ok(true);
        }
        Ok(false)
    }
    pub fn create_vault_item(&mut self, t: &str, folder: bool) -> R<()> {
        let base = if !folder && t.to_ascii_lowercase().ends_with(".md") {
            &t[..t.len() - 3]
        } else {
            t
        };
        if !dav::safe(base) || base.contains(['#', '[', ']', '^']) {
            return Err("Choose a plain name without slashes, #, ^ or brackets".into());
        }
        let name = join(
            &self.vault.dir,
            &if folder {
                base.to_owned()
            } else {
                format!("{base}.md")
            },
        );
        let dest = path(&name)?;
        if dest.try_exists()? || name.split('/').count() > if folder { 16 } else { 17 } {
            return Err("Choose another name or a shorter path".into());
        }
        if folder {
            fs::create_dir(dest)?;
            self.vault.dir = name;
            self.vault.filter.clear();
            self.show("vault");
        } else {
            if trash::blocked(&trash::identity(&name))? {
                return Err("In Trash · Restore first or use another name".into());
            }
            self.vault.trail.clear();
            self.vault.scroll = 0;
            self.vault.filter.clear();
            self.vault.editor = Default::default();
            self.edit("md", &name, &format!("# {base}\n\n"));
        }
        Ok(())
    }
}

// Only follow local targets. A basename is useful for Obsidian links but
// silently choosing the wrong copy is worse than showing an ambiguous link.
pub fn resolve(from: &str, href: &str) -> R<(String, String)> {
    let (raw, anchor) = href.split_once('#').unwrap_or((href, ""));
    let decode = |s: &str| {
        percent_encoding::percent_decode_str(s)
            .decode_utf8()
            .map(|s| s.into_owned())
    };
    let anchor = decode(anchor)?;
    if raw.is_empty() {
        return Ok((from.into(), anchor));
    }
    let name = decode(raw)?;
    if name.contains([':', '\\']) || name.starts_with("//") {
        return Err("Only local vault links open in Folio".into());
    }
    let mut candidates = vec![];
    for base in [parent(from), ""] {
        let mut parts = vec![];
        if !name.starts_with('/') && !base.is_empty() {
            parts.extend(base.split('/'))
        }
        let mut valid = true;
        for p in name.trim_start_matches('/').split('/') {
            match p {
                "." => (),
                ".." => {
                    if parts.pop().is_none() {
                        valid = false;
                        break;
                    }
                }
                _ if dav::safe(p) => parts.push(p),
                _ => return Err("Invalid note link".into()),
            }
        }
        if !valid || parts.is_empty() {
            continue;
        }
        let rel = parts.join("/");
        for target in [rel.clone(), format!("{rel}.md")] {
            if path(&target)?.is_file() {
                return Ok((target, anchor));
            }
            candidates.push(target.to_lowercase());
        }
    }
    if !name.contains('/') && !candidates.is_empty() {
        let mut files = vec![];
        walk(&notes(), &notes(), &mut files, 0);
        let mut found = files
            .into_iter()
            .filter(|p| candidates.contains(&leaf(p).to_lowercase()));
        if let Some(first) = found.next() {
            if found.next().is_some() {
                return Err("Ambiguous link · Include the folder name".into());
            }
            return Ok((first, anchor));
        }
    }
    Err("Linked file unavailable in this vault".into())
}
