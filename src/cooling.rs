use std::fs;
use std::path::{Path, PathBuf};

use crate::ui::{
    render_bar, render_box,
    BoxLine, BoxStyle, ColorMode, strip_ansi_len,
    RESET, CYAN, BOLD,
};

const COOLING_COLOR: &str = CYAN;

#[derive(Debug, Clone)]
pub struct Fan {
    pub label: String,
    pub input_path: PathBuf,
    pub rpm: u32,
    pub max_rpm: u32,
}

#[derive(Debug)]
pub struct Cooling {
    pub fans: Vec<Fan>,
}

impl Cooling {
    pub fn new() -> Self {
        let mut cooling = Self { fans: Vec::new() };
        cooling.discover_fans();
        cooling.update();
        cooling
    }

    pub fn update(&mut self) {
        for fan in &mut self.fans {
            if let Ok(content) = fs::read_to_string(&fan.input_path) {
                if let Ok(val) = content.trim().parse::<u32>() {
                    fan.rpm = val;
                    if fan.rpm > fan.max_rpm {
                        fan.max_rpm = fan.rpm;
                    }
                }
            }
        }
    }

    pub fn display(&self, width: usize) -> Vec<String> {
        let inner_width = width.saturating_sub(2);
        let lines = self.render_lines(inner_width);

        let title = format!("{COOLING_COLOR}{BOLD}Cooling{RESET}");

        let style = BoxStyle {
            color_code: CYAN,
            title,
            width,
        };

        render_box(&lines, &style)
    }

    pub fn render_lines(&self, inner_width: usize) -> Vec<BoxLine> {
        let content_width = inner_width.saturating_sub(2);
        let mut lines = Vec::new();

        if self.fans.is_empty() {
            lines.push(BoxLine::Center("No Fan Sensors Detected".to_string()));
            return lines;
        }

        let max_label_len = self
            .fans
            .iter()
            .map(|f| f.label.chars().count())
            .max()
            .unwrap_or(8)
            .max(10);

        for fan in &self.fans {
            let label_str = format!("{:<width$}", fan.label, width = max_label_len);

            let rpm_str = format!("{:4} RPM", fan.rpm);

            let prefix = format!("{}  {} ", label_str, rpm_str);
            let prefix_len = strip_ansi_len(&prefix);

            let percent = if fan.max_rpm > 0 {
                (fan.rpm as f64 / fan.max_rpm as f64 * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            };

            let bar_width = content_width.saturating_sub(prefix_len).max(4);
            let bar = render_bar(
                percent,
                bar_width,
                ColorMode::DynamicThreshold,
                '░',
            );

            lines.push(BoxLine::Left(format!("{}{}", prefix, bar)));
        }

        lines
    }

    pub fn discover_fans(&mut self) {
        self.fans.clear();
        let hwmon_dir = Path::new("/sys/class/hwmon");
        if !hwmon_dir.is_dir() {
            return;
        }

        if let Ok(entries) = fs::read_dir(hwmon_dir) {
            for entry in entries.flatten() {
                let hwmon_path = entry.path();
                let chip_name = fs::read_to_string(hwmon_path.join("name"))
                    .map(|s| s.trim().to_string())
                    .unwrap_or_else(|_| "hwmon".to_string());

                if let Ok(files) = fs::read_dir(&hwmon_path) {
                    for file in files.flatten() {
                        let filename = file.file_name().to_string_lossy().to_string();
                        if filename.starts_with("fan") && filename.ends_with("_input") {
                            let prefix = &filename[..filename.len() - 6]; // e.g. "fan1"

                            let label = fs::read_to_string(hwmon_path.join(format!("{}_label", prefix)))
                                .map(|s| s.trim().to_string())
                                .unwrap_or_else(|_| {
                                    format!("{}: {}", chip_name, prefix.to_uppercase())
                                });

                            let max_rpm = fs::read_to_string(hwmon_path.join(format!("{}_max", prefix)))
                                .ok()
                                .and_then(|s| s.trim().parse::<u32>().ok())
                                .unwrap_or(2500);

                            self.fans.push(Fan {
                                label,
                                input_path: file.path(),
                                rpm: 0,
                                max_rpm: max_rpm.max(1000),
                            });
                        }
                    }
                }
            }
        }

        self.fans.sort_by(|a, b| a.label.cmp(&b.label));
    }
}