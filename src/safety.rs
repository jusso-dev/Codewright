use anyhow::{Context, Result, bail};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathMode {
    Workspace,
    Yolo,
}

#[derive(Debug, Clone)]
pub struct Workspace {
    root: PathBuf,
    current_dir: PathBuf,
    mode: PathMode,
}

impl Workspace {
    pub fn new(root: impl AsRef<Path>) -> Result<Self> {
        Self::with_mode(root, PathMode::Workspace)
    }

    pub fn yolo(root: impl AsRef<Path>) -> Result<Self> {
        Self::with_mode(root, PathMode::Yolo)
    }

    pub fn with_mode(root: impl AsRef<Path>, mode: PathMode) -> Result<Self> {
        let root = root.as_ref().canonicalize().with_context(|| {
            format!("workspace root does not exist: {}", root.as_ref().display())
        })?;
        if !root.is_dir() {
            bail!("workspace root is not a directory: {}", root.display());
        }

        Ok(Self {
            current_dir: root.clone(),
            root,
            mode,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn current_dir(&self) -> &Path {
        &self.current_dir
    }

    pub fn mode(&self) -> PathMode {
        self.mode
    }

    pub fn is_yolo(&self) -> bool {
        self.mode == PathMode::Yolo
    }

    pub fn set_current_dir(&mut self, path: impl AsRef<Path>) -> Result<()> {
        let resolved = self.resolve_existing(path.as_ref())?;
        if !resolved.is_dir() {
            bail!("path is not a directory: {}", self.display_path(&resolved));
        }
        self.current_dir = resolved;
        Ok(())
    }

    pub fn resolve_existing(&self, input: impl AsRef<Path>) -> Result<PathBuf> {
        let raw = input.as_ref();
        self.reject_parent_components(raw)?;
        let joined = self.join_user_path(raw);
        let canonical = joined
            .canonicalize()
            .with_context(|| format!("path does not exist: {}", raw.display()))?;
        self.ensure_inside_root(&canonical)?;
        Ok(canonical)
    }

    pub fn resolve_for_write(&self, input: impl AsRef<Path>) -> Result<PathBuf> {
        let raw = input.as_ref();
        self.reject_parent_components(raw)?;
        let joined = self.join_user_path(raw);

        if joined.exists() {
            let canonical = joined
                .canonicalize()
                .with_context(|| format!("failed to resolve path: {}", raw.display()))?;
            self.ensure_inside_root(&canonical)?;
            return Ok(canonical);
        }

        let nearest = nearest_existing_ancestor(&joined)
            .with_context(|| format!("no existing parent for path: {}", raw.display()))?;
        let canonical_parent = nearest
            .canonicalize()
            .with_context(|| format!("failed to resolve parent: {}", nearest.display()))?;
        self.ensure_inside_root(&canonical_parent)?;
        Ok(joined)
    }

    pub fn display_path(&self, path: impl AsRef<Path>) -> String {
        match path.as_ref().strip_prefix(&self.root) {
            Ok(relative) if relative.as_os_str().is_empty() => ".".to_string(),
            Ok(relative) => relative.display().to_string(),
            Err(_) => path.as_ref().display().to_string(),
        }
    }

    fn join_user_path(&self, raw: &Path) -> PathBuf {
        let expanded = expand_home(raw);
        if expanded.is_absolute() {
            expanded
        } else {
            self.current_dir.join(expanded)
        }
    }

    fn reject_parent_components(&self, raw: &Path) -> Result<()> {
        if self.is_yolo() {
            return Ok(());
        }

        for component in raw.components() {
            if matches!(component, Component::ParentDir) {
                bail!("paths containing '..' are not allowed");
            }
        }
        Ok(())
    }

    fn ensure_inside_root(&self, path: &Path) -> Result<()> {
        if self.is_yolo() {
            return Ok(());
        }

        if path.starts_with(&self.root) {
            Ok(())
        } else {
            bail!(
                "path escapes workspace root: {} is outside {}",
                path.display(),
                self.root.display()
            );
        }
    }
}

fn expand_home(path: &Path) -> PathBuf {
    let Some(raw) = path.to_str() else {
        return path.to_path_buf();
    };

    if raw == "~" {
        return std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| path.to_path_buf());
    }

    if let Some(rest) = raw.strip_prefix("~/")
        && let Some(home) = std::env::var_os("HOME")
    {
        return PathBuf::from(home).join(rest);
    }

    path.to_path_buf()
}

fn nearest_existing_ancestor(path: &Path) -> Option<PathBuf> {
    let mut cursor = path;
    loop {
        if cursor.exists() {
            return Some(cursor.to_path_buf());
        }
        cursor = cursor.parent()?;
    }
}
