//! 仅通过主窗口的原生保存框选择目标。网页侧只提交指定格式和内容。
use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use tauri::Window;
use tempfile::NamedTempFile;

#[derive(Debug, Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Csv,
    Match,
    Career,
    Notes,
}

impl Kind {
    fn file(self) -> (&'static str, &'static str) {
        match self {
            Self::Csv => ("BAX-matches", "csv"),
            Self::Match => ("BAX-match", "png"),
            Self::Career => ("BAX-career", "png"),
            Self::Notes => ("BAX-notes", "txt"),
        }
    }
}

fn save(kind: Kind, content: &str, target: &Path) -> Result<()> {
    let (_, extension) = kind.file();
    ensure!(
        target
            .extension()
            .is_some_and(|v| v.eq_ignore_ascii_case(extension)),
        "文件格式不符"
    );
    // 先在同目录完整写入，再原子替换用户在保存框确认的文件。
    let mut temp = NamedTempFile::new_in(target.parent().context("请选择保存目录")?)?;
    if matches!(kind, Kind::Match | Kind::Career) {
        let png = STANDARD.decode(content)?;
        ensure!(png.starts_with(b"\x89PNG\r\n\x1a\n"), "图片格式不符");
        temp.write_all(&png)?;
    } else {
        temp.write_all(content.as_bytes())?;
    }
    temp.as_file().sync_all()?;
    temp.persist(target)?;
    Ok(())
}

/// 返回 false 表示关闭了保存框。路径仅在主进程内使用。
#[tauri::command]
pub async fn save_local_export(
    window: Window,
    kind: Kind,
    content: String,
) -> Result<bool, String> {
    if window.label() != crate::app::MAIN_LABEL {
        return Err("请在主窗口操作".into());
    }
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(move || {
            let (stem, ext) = kind.file();
            let Some(target) = rfd::FileDialog::new()
                .set_parent(&window)
                .add_filter(ext.to_ascii_uppercase(), &[ext])
                .set_file_name(format!("{stem}.{ext}"))
                .save_file()
            else {
                return Ok(false);
            };
            save(kind, &content, &target)
                .map(|()| true)
                .map_err(|_| "保存文件失败".to_owned())
        })
        .await
        .map_err(|_| "保存文件失败".to_owned())?
    }
    #[cfg(not(windows))]
    {
        let _ = (kind, content);
        Err("仅支持 Windows".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_utf8_and_png_only_to_the_selected_format() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let csv = dir.path().join("里加.CSV");
        save(Kind::Csv, "\u{feff}地标\r\n", &csv)?;
        assert_eq!(std::fs::read_to_string(csv)?, "\u{feff}地标\r\n");
        let notes = dir.path().join("draft.txt");
        save(Kind::Notes, "笔记", &notes)?;
        assert_eq!(std::fs::read_to_string(notes)?, "笔记");
        let png = dir.path().join("share.png");
        save(Kind::Match, "iVBORw0KGgo=", &png)?;
        assert_eq!(std::fs::read(png)?, b"\x89PNG\r\n\x1a\n");
        Ok(())
    }

    #[test]
    fn bad_extension_or_broken_image_leaves_previous_file_intact() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let png = dir.path().join("existing.png");
        std::fs::write(&png, "original")?;
        assert!(save(Kind::Csv, "text", &png).is_err());
        assert!(save(Kind::Match, "invalid", &png).is_err());
        assert!(save(Kind::Match, "SGVsbG8=", &png).is_err());
        assert_eq!(std::fs::read_to_string(png)?, "original");
        Ok(())
    }
}
