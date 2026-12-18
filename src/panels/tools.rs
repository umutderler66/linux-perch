//! Tools tab: native Linux/GNOME D-Bus screenshot triggers, file picker, and async local file converter.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use chrono::Local;

use crate::config::ThemeColors;
use crate::events::AppEvent;
use crate::geometry::RectF;
use crate::i18n::{self, Lang};
use crate::panels::{Panel, PanelCtx, PanelId};
use crate::platform::dbus;
use crate::platform::desktop::{command_exists, detect_desktop_env};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::icons::{self, Icon};
use crate::ui::painter::{FontWeight, Painter, TextAlign};

#[derive(Default)]
pub struct ToolsPanel {
    pub staged_file: Option<PathBuf>,
    pub status: Option<String>,
}

impl ToolsPanel {
    pub fn set_staged_file(&mut self, path: PathBuf) {
        self.staged_file = Some(path);
        self.status = None;
    }
}

impl Panel for ToolsPanel {
    fn id(&self) -> PanelId {
        PanelId::Tools
    }

    fn draw(
        &mut self,
        p: &mut Painter,
        area: RectF,
        theme: &ThemeColors,
        lang: Lang,
        hits: &mut Vec<HitRegion>,
    ) {
        // Top section: Screenshot
        let shot_card = RectF::new(area.x, area.y, area.w, 82.0);
        p.fill_rounded_rect(shot_card, 13.0, theme.card_bg);
        p.stroke_rounded_rect(shot_card, 13.0, 1.0, theme.border);
        icons::draw_icon(
            p,
            Icon::Camera,
            RectF::new(shot_card.x + 12.0, shot_card.y + 10.0, 16.0, 16.0),
            theme.accent,
        );
        p.draw_text(
            RectF::new(shot_card.x + 34.0, shot_card.y + 8.0, 200.0, 20.0),
            i18n::t(lang, "tools.screenshot"),
            12.5,
            FontWeight::SemiBold,
            theme.text,
            TextAlign::Left,
        );

        let btns = [
            (i18n::t(lang, "tools.area"), Action::ToolsScreenshotArea),
            (i18n::t(lang, "tools.window"), Action::ToolsScreenshotWindow),
            (
                i18n::t(lang, "tools.fullscreen"),
                Action::ToolsScreenshotFull,
            ),
        ];
        let bw = (shot_card.w - 40.0) / 3.0;
        for (i, (label, act)) in btns.into_iter().enumerate() {
            let br = RectF::new(
                shot_card.x + 12.0 + i as f32 * (bw + 8.0),
                shot_card.y + 36.0,
                bw,
                34.0,
            );
            p.fill_rounded_rect(br, 9.0, theme.card_hover);
            p.draw_text(
                br,
                label,
                11.5,
                FontWeight::SemiBold,
                theme.text,
                TextAlign::Center,
            );
            hits.push(HitRegion::new(br, act));
        }

        // Bottom section: Local File Converter
        let conv_h = area.bottom() - shot_card.bottom() - 12.0;
        if conv_h < 76.0 {
            return;
        }
        let conv_card = RectF::new(area.x, shot_card.bottom() + 12.0, area.w, conv_h);
        p.fill_rounded_rect(conv_card, 13.0, theme.card_bg);
        p.stroke_rounded_rect(conv_card, 13.0, 1.0, theme.border);
        icons::draw_icon(
            p,
            Icon::Convert,
            RectF::new(conv_card.x + 12.0, conv_card.y + 10.0, 16.0, 16.0),
            theme.accent,
        );
        p.draw_text(
            RectF::new(conv_card.x + 34.0, conv_card.y + 8.0, 220.0, 20.0),
            i18n::t(lang, "tools.convert"),
            12.5,
            FontWeight::SemiBold,
            theme.text,
            TextAlign::Left,
        );

        let pick_r = RectF::new(conv_card.right() - 96.0, conv_card.y + 7.0, 84.0, 22.0);
        p.fill_rounded_rect(pick_r, 7.0, theme.card_hover);
        p.draw_text(
            pick_r,
            i18n::t(lang, "tools.pick_btn"),
            10.5,
            FontWeight::SemiBold,
            theme.accent,
            TextAlign::Center,
        );
        hits.push(HitRegion::new(pick_r, Action::ToolsPickFile));

        let sub = self
            .status
            .as_deref()
            .or_else(|| {
                self.staged_file
                    .as_ref()
                    .and_then(|f| f.file_name())
                    .and_then(|s| s.to_str())
            })
            .unwrap_or_else(|| i18n::t(lang, "tools.pick_file"));
        p.draw_text(
            RectF::new(
                conv_card.x + 12.0,
                conv_card.y + 32.0,
                conv_card.w - 24.0,
                18.0,
            ),
            sub,
            11.0,
            FontWeight::Regular,
            theme.subtext,
            TextAlign::Left,
        );

        let targets = ["png", "jpg", "webp", "mp3", "mp4", "pdf"];
        let tw = (conv_card.w - 24.0 - 5.0 * 6.0) / 6.0;
        let ty = conv_card.bottom() - 40.0;
        for (i, ext) in targets.into_iter().enumerate() {
            let tr = RectF::new(conv_card.x + 12.0 + i as f32 * (tw + 6.0), ty, tw, 28.0);
            let active = self.staged_file.is_some();
            p.fill_rounded_rect(
                tr,
                8.0,
                if active {
                    theme.accent.scale_alpha(0.24)
                } else {
                    theme.card_hover
                },
            );
            p.draw_text(
                tr,
                &ext.to_ascii_uppercase(),
                10.5,
                FontWeight::Bold,
                if active { theme.text } else { theme.subtext },
                TextAlign::Center,
            );
            hits.push(HitRegion::new(
                tr,
                Action::ToolsConvertFormat(ext.to_string()),
            ));
        }
    }

    fn on_action(&mut self, action: &Action, ctx: &mut PanelCtx) -> bool {
        let lang = ctx.lang;
        match action {
            Action::ToolsScreenshotArea => {
                spawn_screenshot("area", lang, ctx.tx.clone());
                self.status = Some(
                    if lang == Lang::Tr {
                        "Alan yakalanıyor…"
                    } else {
                        "Capturing area…"
                    }
                    .into(),
                );
                true
            }
            Action::ToolsScreenshotWindow => {
                spawn_screenshot("window", lang, ctx.tx.clone());
                self.status = Some(
                    if lang == Lang::Tr {
                        "Pencere yakalanıyor…"
                    } else {
                        "Capturing window…"
                    }
                    .into(),
                );
                true
            }
            Action::ToolsScreenshotFull => {
                spawn_screenshot("full", lang, ctx.tx.clone());
                self.status = Some(
                    if lang == Lang::Tr {
                        "Ekran yakalanıyor…"
                    } else {
                        "Capturing screen…"
                    }
                    .into(),
                );
                true
            }
            Action::ToolsPickFile => {
                let tx = ctx.tx.clone();
                std::thread::Builder::new()
                    .name("tools-pick".into())
                    .spawn(move || match pick_single_file() {
                        Ok(Some(p)) => tx.send(AppEvent::ToolsFilePicked(p)),
                        Ok(None) => {}
                        Err(msg) => tx.send(AppEvent::ToolsStatus(msg)),
                    })
                    .ok();
                true
            }
            Action::ToolsConvertFormat(ext) => {
                if let Some(src) = self.staged_file.clone() {
                    let ext_s = ext.clone();
                    let tx = ctx.tx.clone();
                    let prefix = i18n::t(lang, "tools.converted").to_string();
                    self.status = Some(if lang == Lang::Tr {
                        format!(".{ext_s} formatına dönüştürülüyor…")
                    } else {
                        format!("Converting to .{ext_s}…")
                    });
                    std::thread::Builder::new()
                        .name("tools-convert".into())
                        .spawn(move || {
                            let msg = match convert_file(&src, &ext_s) {
                                Ok(out) => format!(
                                    "{prefix}: {}",
                                    out.file_name().and_then(|s| s.to_str()).unwrap_or("")
                                ),
                                Err(e) => e,
                            };
                            tx.send(AppEvent::ToolsStatus(msg));
                        })
                        .ok();
                    true
                } else {
                    self.status = Some(i18n::t(lang, "tools.pick_file").to_string());
                    true
                }
            }
            _ => false,
        }
    }

    fn on_event(&mut self, event: &AppEvent, _ctx: &mut PanelCtx) -> bool {
        match event {
            AppEvent::ToolsStatus(msg) => {
                self.status = Some(msg.clone());
                true
            }
            AppEvent::ToolsFilePicked(path) => {
                self.set_staged_file(path.clone());
                true
            }
            _ => false,
        }
    }
}

fn spawn_screenshot(mode: &'static str, lang: Lang, tx: crate::events::EventSender) {
    std::thread::Builder::new()
        .name("screenshot".into())
        .spawn(move || {
            std::thread::sleep(Duration::from_millis(250));
            let res = take_screenshot(mode, lang);
            tx.send(AppEvent::ToolsStatus(res));
        })
        .ok();
}

fn pick_single_file() -> Result<Option<PathBuf>, String> {
    if command_exists("zenity") {
        if let Ok(out) = Command::new("zenity")
            .args(["--file-selection", "--title=Select file"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            && out.status.success()
        {
            let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !p.is_empty() {
                return Ok(Some(PathBuf::from(p)));
            }
        }
        return Ok(None);
    }
    if command_exists("kdialog") {
        if let Ok(out) = Command::new("kdialog")
            .arg("--getopenfilename")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            && out.status.success()
        {
            let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !p.is_empty() {
                return Ok(Some(PathBuf::from(p)));
            }
        }
        return Ok(None);
    }
    Err("Install zenity or kdialog to pick files (or drag & drop)".into())
}

fn take_screenshot(mode: &str, lang: Lang) -> String {
    let dir = dirs::picture_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("LinuxPerch");
    let _ = std::fs::create_dir_all(&dir);
    let ts = Local::now().format("%Y-%m-%d_%H-%M-%S");
    let out = dir.join(format!("shot-{ts}.png"));
    let out_s = out.display().to_string();

    let de = detect_desktop_env().to_ascii_lowercase();
    if (de.contains("gnome") || de.contains("ubuntu"))
        && let Ok(true) = dbus::take_gnome_screenshot_dbus(mode, &out_s)
    {
        return out_s;
    }

    if command_exists("grim") {
        if mode == "area" && command_exists("slurp") {
            let geom = Command::new("slurp")
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .ok();
            if let Some(g) = geom
                && g.status.success()
            {
                let region = String::from_utf8_lossy(&g.stdout).trim().to_string();
                let st = Command::new("grim")
                    .args(["-g", &region, &out_s])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
                if st.is_ok_and(|s| s.success()) && out.exists() {
                    return out_s;
                }
            }
        }
        let st = Command::new("grim")
            .arg(&out_s)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if st.is_ok_and(|s| s.success()) && out.exists() {
            return out_s;
        }
    }
    if command_exists("spectacle") {
        let flag = match mode {
            "area" => "-r",
            "window" => "-a",
            _ => "-f",
        };
        let st = Command::new("spectacle")
            .args(["-b", flag, "-o", &out_s])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if st.is_ok_and(|s| s.success()) && out.exists() {
            return out_s;
        }
    }
    if command_exists("gnome-screenshot") {
        let flag = match mode {
            "area" => "-a",
            "window" => "-w",
            _ => "-f",
        };
        let st = Command::new("gnome-screenshot")
            .args([flag, &out_s])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if st.is_ok_and(|s| s.success()) && out.exists() {
            return out_s;
        }
    }
    if command_exists("scrot") {
        let mut cmd = Command::new("scrot");
        if mode == "area" {
            cmd.arg("-s");
        } else if mode == "window" {
            cmd.arg("-u");
        }
        let st = cmd
            .arg(&out_s)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if st.is_ok_and(|s| s.success()) && out.exists() {
            return out_s;
        }
    }
    if command_exists("import") {
        let mut cmd = Command::new("import");
        if mode == "full" {
            cmd.args(["-window", "root"]);
        }
        let st = cmd
            .arg(&out_s)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if st.is_ok_and(|s| s.success()) && out.exists() {
            return out_s;
        }
    }
    if lang == Lang::Tr {
        "Ekran görüntüsü alınamadı (GNOME / grim / spectacle / scrot / import)".to_string()
    } else {
        "Screenshot unavailable (GNOME D-Bus / grim / spectacle / scrot / import)".to_string()
    }
}

/// Generates a non-overwriting destination path next to `src`.
pub fn unique_output_path(src: &Path, new_ext: &str) -> PathBuf {
    let parent = src.parent().unwrap_or_else(|| Path::new("."));
    let stem = src
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("converted");
    let first = parent.join(format!("{stem}.{new_ext}"));
    if !first.exists() {
        return first;
    }
    for n in 1..=999 {
        let cand = parent.join(format!("{stem} ({n}).{new_ext}"));
        if !cand.exists() {
            return cand;
        }
    }
    parent.join(format!("{stem}-out.{new_ext}"))
}

/// Converts `src` locally into `target_ext` without modifying or overwriting `src`.
pub fn convert_file(src: &Path, target_ext: &str) -> Result<PathBuf, String> {
    if !src.exists() {
        return Err("Source file does not exist".into());
    }
    let ext_low = target_ext.trim_start_matches('.').to_ascii_lowercase();
    let dst = unique_output_path(src, &ext_low);

    // Pure-Rust image conversion (zero external dependencies)
    if matches!(
        ext_low.as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tiff"
    ) && let Ok(img) = image::open(src)
    {
        if ext_low == "jpg" || ext_low == "jpeg" {
            img.to_rgb8()
                .save(&dst)
                .map_err(|e| format!("save jpg: {e}"))?;
        } else {
            img.save(&dst).map_err(|e| format!("save image: {e}"))?;
        }
        return Ok(dst);
    }

    // Audio / video via ffmpeg
    if matches!(ext_low.as_str(), "mp3" | "wav" | "flac" | "m4a" | "mp4") {
        if !command_exists("ffmpeg") {
            return Err("ffmpeg is required for audio/video conversion".into());
        }
        let status = Command::new("ffmpeg")
            .args([
                "-y",
                "-i",
                &src.display().to_string(),
                &dst.display().to_string(),
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| format!("ffmpeg: {e}"))?;
        if status.success() {
            return Ok(dst);
        }
        return Err("ffmpeg failed to convert file".into());
    }

    // Documents via LibreOffice headless (use a temporary dir so existing PDFs are never overwritten)
    if ext_low == "pdf" && command_exists("libreoffice") {
        let tmp_dir = std::env::temp_dir().join(format!(
            "linux_perch_lo_{}_{}",
            std::process::id(),
            Local::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = std::fs::create_dir_all(&tmp_dir);
        let status = Command::new("libreoffice")
            .args([
                "--headless",
                "--convert-to",
                "pdf",
                "--outdir",
                &tmp_dir.display().to_string(),
                &src.display().to_string(),
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| format!("libreoffice: {e}"))?;
        let stem = src
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("converted");
        let produced = tmp_dir.join(format!("{stem}.pdf"));
        if status.success() && produced.exists() {
            let move_res = std::fs::rename(&produced, &dst)
                .or_else(|_| std::fs::copy(&produced, &dst).map(|_| ()));
            let _ = std::fs::remove_dir_all(&tmp_dir);
            move_res.map_err(|e| format!("save pdf: {e}"))?;
            return Ok(dst);
        }
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    Err(format!("Unsupported conversion to .{ext_low}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_png_to_jpg_and_webp_without_overwriting_original() {
        let dir = std::env::temp_dir().join(format!("linux_perch_conv_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("sample.png");
        let img = image::RgbaImage::from_pixel(16, 16, image::Rgba([40, 180, 220, 255]));
        img.save(&src).unwrap();

        let jpg = convert_file(&src, "jpg").expect("png -> jpg");
        assert!(jpg.exists());
        assert_ne!(jpg, src);

        let webp = convert_file(&src, "webp").expect("png -> webp");
        assert!(webp.exists());

        // Second conversion must auto-number instead of overwriting
        let jpg2 = convert_file(&src, "jpg").expect("second png -> jpg");
        assert_ne!(jpg2, jpg);
        assert!(jpg2.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
