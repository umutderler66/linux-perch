//! Task Manager tab: asynchronous `/proc` CPU/RAM sparklines and process termination.

use std::collections::HashMap;
use std::fs;
use std::process::{Command, Stdio};

use crate::config::{Rgba, SortBy, ThemeColors};
use crate::events::AppEvent;
use crate::geometry::RectF;
use crate::i18n::{self, Lang};
use crate::panels::{Panel, PanelCtx, PanelId};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::icons::{self, Icon};
use crate::ui::painter::{FontWeight, Painter, TextAlign};
use crate::ui::scroll::ScrollState;

#[derive(Clone, Debug)]
pub struct ProcEntry {
    pub pid: u32,
    pub name: String,
    pub cpu_pct: f32,
    pub mem_mb: f32,
}

/// Background `/proc` delta sampler so Task Manager never blocks the UI thread.
pub struct ProcSampler {
    prev_total_jiffies: u64,
    prev_idle_jiffies: u64,
    prev_pid_jiffies: HashMap<u32, u64>,
}

impl Default for ProcSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl ProcSampler {
    pub fn new() -> Self {
        Self {
            prev_total_jiffies: 0,
            prev_idle_jiffies: 0,
            prev_pid_jiffies: HashMap::new(),
        }
    }

    pub fn sample(&mut self) -> (f32, f32, Vec<ProcEntry>) {
        let (total, idle) = read_proc_stat_totals().unwrap_or((1, 0));
        let d_total = total.saturating_sub(self.prev_total_jiffies).max(1);
        let d_idle = idle.saturating_sub(self.prev_idle_jiffies);
        let cpu_frac = if self.prev_total_jiffies > 0 {
            (1.0 - (d_idle as f32 / d_total as f32)).clamp(0.0, 1.0)
        } else {
            0.12
        };
        self.prev_total_jiffies = total;
        self.prev_idle_jiffies = idle;

        let mem_frac = read_proc_meminfo_frac().unwrap_or(0.45);
        let mut next_map = HashMap::new();
        let mut list = Vec::new();
        if let Ok(entries) = fs::read_dir("/proc") {
            for e in entries.flatten() {
                let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else {
                    continue;
                };
                if let Some((name, jiffies, rss_mb)) = read_proc_pid(pid) {
                    let prev_j = self.prev_pid_jiffies.get(&pid).copied().unwrap_or(jiffies);
                    let dj = jiffies.saturating_sub(prev_j);
                    let pct = ((dj as f32 / d_total as f32) * 100.0).clamp(0.0, 100.0);
                    next_map.insert(pid, jiffies);
                    list.push(ProcEntry {
                        pid,
                        name,
                        cpu_pct: pct,
                        mem_mb: rss_mb,
                    });
                }
            }
        }
        self.prev_pid_jiffies = next_map;
        (cpu_frac, mem_frac, list)
    }
}

pub struct TaskMgrPanel {
    pub cpu_history: Vec<f32>,
    pub mem_history: Vec<f32>,
    pub procs: Vec<ProcEntry>,
    pub sort_by: SortBy,
    pub scroll: ScrollState,
}

impl Default for TaskMgrPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl TaskMgrPanel {
    pub fn new() -> Self {
        Self {
            cpu_history: vec![0.12; 8],
            mem_history: vec![read_proc_meminfo_frac().unwrap_or(0.42); 8],
            procs: Vec::new(),
            sort_by: SortBy::Cpu,
            scroll: ScrollState::default(),
        }
    }

    pub fn set_demo_data(&mut self) {
        self.cpu_history = vec![
            0.18, 0.22, 0.31, 0.28, 0.42, 0.36, 0.29, 0.34, 0.45, 0.38, 0.32, 0.27, 0.31, 0.35,
            0.29, 0.26,
        ];
        self.mem_history = vec![
            0.52, 0.53, 0.54, 0.54, 0.55, 0.56, 0.55, 0.57, 0.58, 0.57, 0.56, 0.58, 0.59, 0.58,
            0.57, 0.58,
        ];
        self.procs = vec![
            ProcEntry {
                pid: 4120,
                name: "firefox".into(),
                cpu_pct: 14.2,
                mem_mb: 1240.0,
            },
            ProcEntry {
                pid: 2819,
                name: "rust-analyzer".into(),
                cpu_pct: 9.8,
                mem_mb: 890.0,
            },
            ProcEntry {
                pid: 1904,
                name: "spotify".into(),
                cpu_pct: 3.4,
                mem_mb: 420.0,
            },
            ProcEntry {
                pid: 5012,
                name: "kitty".into(),
                cpu_pct: 1.9,
                mem_mb: 118.0,
            },
        ];
    }

    fn apply_sample(&mut self, cpu_frac: f32, mem_frac: f32, procs: Vec<ProcEntry>) {
        self.cpu_history.push(cpu_frac);
        if self.cpu_history.len() > 28 {
            self.cpu_history.remove(0);
        }
        self.mem_history.push(mem_frac);
        if self.mem_history.len() > 28 {
            self.mem_history.remove(0);
        }
        self.procs = procs;
        self.sort_procs();
    }

    fn sort_procs(&mut self) {
        match self.sort_by {
            SortBy::Cpu => self.procs.sort_by(|a, b| {
                b.cpu_pct
                    .partial_cmp(&a.cpu_pct)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| {
                        b.mem_mb
                            .partial_cmp(&a.mem_mb)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
            }),
            SortBy::Memory => self.procs.sort_by(|a, b| {
                b.mem_mb
                    .partial_cmp(&a.mem_mb)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
        }
    }
}

impl Panel for TaskMgrPanel {
    fn id(&self) -> PanelId {
        PanelId::TaskMgr
    }

    fn on_open(&mut self, ctx: &mut PanelCtx) {
        if self.procs.is_empty() {
            let tx = ctx.tx.clone();
            std::thread::Builder::new()
                .name("taskmgr-open".into())
                .spawn(move || {
                    let mut s = ProcSampler::new();
                    let (cpu_frac, mem_frac, procs) = s.sample();
                    tx.send(AppEvent::TaskMgrSampled {
                        cpu_frac,
                        mem_frac,
                        procs,
                    });
                })
                .ok();
        }
    }

    fn draw(
        &mut self,
        p: &mut Painter,
        area: RectF,
        theme: &ThemeColors,
        lang: Lang,
        hits: &mut Vec<HitRegion>,
    ) {
        let gap = 10.0;
        let card_w = (area.w - gap) * 0.5;
        let cpu_r = RectF::new(area.x, area.y, card_w, 64.0);
        let mem_r = RectF::new(cpu_r.right() + gap, area.y, card_w, 64.0);

        let cur_cpu = self.cpu_history.last().copied().unwrap_or(0.0) * 100.0;
        let cur_mem = self.mem_history.last().copied().unwrap_or(0.0) * 100.0;

        for (card, label, val, hist, color) in [
            (
                cpu_r,
                i18n::t(lang, "taskmgr.cpu"),
                cur_cpu,
                &self.cpu_history,
                theme.accent,
            ),
            (
                mem_r,
                i18n::t(lang, "taskmgr.mem"),
                cur_mem,
                &self.mem_history,
                Rgba(168, 85, 247, 255),
            ),
        ] {
            p.fill_rounded_rect(card, 12.0, theme.card_bg);
            p.stroke_rounded_rect(card, 12.0, 1.0, theme.border);
            p.draw_text(
                RectF::new(card.x + 12.0, card.y + 6.0, 90.0, 18.0),
                label,
                11.0,
                FontWeight::SemiBold,
                theme.subtext,
                TextAlign::Left,
            );
            p.draw_text(
                RectF::new(card.right() - 74.0, card.y + 5.0, 62.0, 20.0),
                &format!("{val:.0}%"),
                13.0,
                FontWeight::Bold,
                theme.text,
                TextAlign::Right,
            );
            p.draw_sparkline(
                RectF::new(card.x + 8.0, card.y + 26.0, card.w - 16.0, 32.0),
                hist,
                color,
            );
        }

        // Sort pills
        let sort_y = cpu_r.bottom() + 8.0;
        let cpu_sort = RectF::new(area.x, sort_y, 88.0, 20.0);
        let mem_sort = RectF::new(cpu_sort.right() + 6.0, sort_y, 88.0, 20.0);
        p.fill_rounded_rect(
            cpu_sort,
            6.0,
            if self.sort_by == SortBy::Cpu {
                theme.accent.scale_alpha(0.28)
            } else {
                theme.card_bg
            },
        );
        p.fill_rounded_rect(
            mem_sort,
            6.0,
            if self.sort_by == SortBy::Memory {
                theme.accent.scale_alpha(0.28)
            } else {
                theme.card_bg
            },
        );
        p.draw_text(
            cpu_sort,
            i18n::t(lang, "taskmgr.sort_cpu"),
            10.0,
            FontWeight::SemiBold,
            theme.text,
            TextAlign::Center,
        );
        p.draw_text(
            mem_sort,
            i18n::t(lang, "taskmgr.sort_mem"),
            10.0,
            FontWeight::SemiBold,
            theme.text,
            TextAlign::Center,
        );
        hits.push(HitRegion::new(cpu_sort, Action::TaskMgrSortCpu));
        hits.push(HitRegion::new(mem_sort, Action::TaskMgrSortMem));

        let list_top = sort_y + 24.0;
        let list_area = RectF::new(
            area.x,
            list_top,
            area.w,
            (area.bottom() - list_top).max(0.0),
        );
        let stride = 28.0;
        let (first, visible) = self
            .scroll
            .list_window(self.procs.len(), stride, list_area.h);
        let has_bar = self.procs.len() > visible;
        let row_w = if has_bar { area.w - 8.0 } else { area.w };

        let mut y = list_top;
        for proc_item in self.procs.iter().skip(first).take(visible) {
            if y + 25.0 > area.bottom() + 1.0 {
                break;
            }
            let row = RectF::new(area.x, y, row_w, 25.0);
            p.fill_rounded_rect(row, 7.0, theme.card_bg);
            p.draw_text(
                RectF::new(row.x + 10.0, row.y + 3.0, (row.w - 180.0).max(40.0), 19.0),
                &proc_item.name,
                11.5,
                FontWeight::SemiBold,
                theme.text,
                TextAlign::Left,
            );
            p.draw_text(
                RectF::new(row.right() - 165.0, row.y + 3.0, 56.0, 19.0),
                &format!("{:.1}%", proc_item.cpu_pct),
                11.0,
                FontWeight::Medium,
                theme.accent,
                TextAlign::Right,
            );
            p.draw_text(
                RectF::new(row.right() - 104.0, row.y + 3.0, 68.0, 19.0),
                &format!("{:.0} MB", proc_item.mem_mb),
                11.0,
                FontWeight::Regular,
                theme.subtext,
                TextAlign::Right,
            );
            let kill_r = RectF::new(row.right() - 28.0, row.y + 3.0, 19.0, 19.0);
            p.fill_rounded_rect(kill_r, 5.0, theme.danger.scale_alpha(0.22));
            icons::draw_icon(p, Icon::Close, kill_r.inset(4.0), theme.danger);
            hits.push(HitRegion::new(kill_r, Action::TaskMgrEndPid(proc_item.pid)));
            y += stride;
        }
        self.scroll.draw_bar(p, list_area, theme.text);
    }

    fn on_action(&mut self, action: &Action, _ctx: &mut PanelCtx) -> bool {
        match action {
            Action::TaskMgrSortCpu => {
                self.sort_by = SortBy::Cpu;
                self.scroll.reset();
                self.sort_procs();
                true
            }
            Action::TaskMgrSortMem => {
                self.sort_by = SortBy::Memory;
                self.scroll.reset();
                self.sort_procs();
                true
            }
            Action::TaskMgrEndPid(pid) => {
                let target = *pid;
                if target > 1 && target != std::process::id() {
                    std::thread::Builder::new()
                        .name("taskmgr-kill".into())
                        .spawn(move || {
                            let _ = Command::new("kill")
                                .args(["-TERM", &target.to_string()])
                                .stdin(Stdio::null())
                                .stdout(Stdio::null())
                                .stderr(Stdio::null())
                                .status();
                        })
                        .ok();
                    self.procs.retain(|p| p.pid != target);
                }
                true
            }
            _ => false,
        }
    }

    fn on_event(&mut self, event: &AppEvent, _ctx: &mut PanelCtx) -> bool {
        match event {
            AppEvent::TaskMgrSampled {
                cpu_frac,
                mem_frac,
                procs,
            } => {
                self.apply_sample(*cpu_frac, *mem_frac, procs.clone());
                true
            }
            _ => false,
        }
    }

    fn on_wheel(&mut self, delta_y: f32) -> bool {
        self.scroll.scroll_by(delta_y)
    }
}

pub fn parse_proc_stat_line(line: &str) -> Option<(u64, u64)> {
    let rest = line.strip_prefix("cpu ")?;
    let nums: Vec<u64> = rest
        .split_whitespace()
        .filter_map(|s| s.parse::<u64>().ok())
        .collect();
    if nums.len() < 4 {
        return None;
    }
    let idle = nums[3] + nums.get(4).copied().unwrap_or(0);
    let total: u64 = nums.iter().sum();
    Some((total, idle))
}

fn read_proc_stat_totals() -> Option<(u64, u64)> {
    let raw = fs::read_to_string("/proc/stat").ok()?;
    parse_proc_stat_line(raw.lines().next()?)
}

pub fn parse_proc_meminfo_text(raw: &str) -> Option<f32> {
    let mut total_kb = 0u64;
    let mut avail_kb = 0u64;
    for line in raw.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kb = rest.split_whitespace().next()?.parse().ok()?;
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail_kb = rest.split_whitespace().next()?.parse().ok()?;
        }
    }
    if total_kb == 0 {
        return None;
    }
    Some(((total_kb.saturating_sub(avail_kb)) as f32 / total_kb as f32).clamp(0.0, 1.0))
}

fn read_proc_meminfo_frac() -> Option<f32> {
    let raw = fs::read_to_string("/proc/meminfo").ok()?;
    parse_proc_meminfo_text(&raw)
}

fn read_proc_pid(pid: u32) -> Option<(String, u64, f32)> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let open = stat.find('(')?;
    let close = stat.rfind(')')?;
    let name = stat[open + 1..close].to_string();
    let after: Vec<&str> = stat[close + 2..].split_whitespace().collect();
    let utime: u64 = after.get(11)?.parse().ok()?;
    let stime: u64 = after.get(12)?.parse().ok()?;

    let statm = fs::read_to_string(format!("/proc/{pid}/statm")).ok()?;
    let rss_pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    let rss_mb = (rss_pages as f32 * 4096.0) / (1024.0 * 1024.0);
    Some((name, utime + stime, rss_mb))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_stat_and_meminfo() {
        let (total, idle) = parse_proc_stat_line("cpu  100 20 30 800 50 0 0 0 0 0").unwrap();
        assert_eq!(total, 1000);
        assert_eq!(idle, 850);

        let mem = "MemTotal:       16000000 kB\nMemFree:         2000000 kB\nMemAvailable:    8000000 kB\n";
        assert!((parse_proc_meminfo_text(mem).unwrap() - 0.5).abs() < 0.01);
    }
}
