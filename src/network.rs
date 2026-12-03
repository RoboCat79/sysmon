use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};
use sysinfo::Networks;

use crate::MAX_HISTORY_LEN;
use crate::REFRESH_SPARKLINE;
use crate::ui::{
    render_bar, render_box, render_sparkline, format_bytes, format_rate,
    BoxLine, BoxStyle, ColorMode, strip_ansi_len,
    RESET, CYAN, BOLD, BOLD_YELLOW,
};

const NETWORK_COLOR: &str = CYAN;

#[derive(Debug)]
pub struct Network {
    pub active_ifaces: Vec<String>,

    pub total_rx_bytes: u64,
    pub total_tx_bytes: u64,

    pub rx_rate_bps: f64,
    pub tx_rate_bps: f64,

    pub peak_rx_bps: f64,
    pub peak_tx_bps: f64,

    last_raw_rx: HashMap<String, u64>,
    last_raw_tx: HashMap<String, u64>,
    last_tick: Instant,

    pub rx_history: VecDeque<f64>,
    pub tx_history: VecDeque<f64>,
    pub max_history_len: usize,
    pub history_interval: Duration,
    pub last_history_sample: Instant,
}

impl Network {
    pub fn new(networks: &Networks) -> Self {
        let max_history_len = MAX_HISTORY_LEN;

        let mut component = Self {
            active_ifaces: Vec::new(),
            total_rx_bytes: 0,
            total_tx_bytes: 0,
            rx_rate_bps: 0.0,
            tx_rate_bps: 0.0,
            peak_rx_bps: 0.0,
            peak_tx_bps: 0.0,
            last_raw_rx: HashMap::new(),
            last_raw_tx: HashMap::new(),
            last_tick: Instant::now(),
            rx_history: VecDeque::with_capacity(max_history_len),
            tx_history: VecDeque::with_capacity(max_history_len),
            max_history_len,
            history_interval: REFRESH_SPARKLINE,
            last_history_sample: Instant::now() - Duration::from_millis(500),
        };

        component.update(networks);
        component
    }

    pub fn update(&mut self, networks: &Networks) {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_tick).as_secs_f64().max(0.001);

        let mut iface_names: Vec<String> = networks
            .keys()
            .filter(|name| {
                let n = name.as_str();
                n != "lo"
                    && !n.starts_with("veth")
                    && !n.starts_with("br-")
                    && !n.starts_with("docker")
            })
            .cloned()
            .collect();
        iface_names.sort();
        self.active_ifaces = iface_names;

        let mut current_total_rx = 0u64;
        let mut current_total_tx = 0u64;
        let mut delta_rx_sum = 0u64;
        let mut delta_tx_sum = 0u64;

        for iface in &self.active_ifaces {
            if let Some(data) = networks.get(iface) {
                let rx = data.total_received();
                let tx = data.total_transmitted();

                current_total_rx += rx;
                current_total_tx += tx;

                let prev_rx = self.last_raw_rx.get(iface).copied().unwrap_or(rx);
                let prev_tx = self.last_raw_tx.get(iface).copied().unwrap_or(tx);

                delta_rx_sum += rx.saturating_sub(prev_rx);
                delta_tx_sum += tx.saturating_sub(prev_tx);

                self.last_raw_rx.insert(iface.clone(), rx);
                self.last_raw_tx.insert(iface.clone(), tx);
            }
        }

        self.total_rx_bytes = current_total_rx;
        self.total_tx_bytes = current_total_tx;

        self.rx_rate_bps = delta_rx_sum as f64 / elapsed;
        self.tx_rate_bps = delta_tx_sum as f64 / elapsed;

        if self.rx_rate_bps > self.peak_rx_bps {
            self.peak_rx_bps = self.rx_rate_bps;
        }
        if self.tx_rate_bps > self.peak_tx_bps {
            self.peak_tx_bps = self.tx_rate_bps;
        }

        self.record_history_sample();
        self.last_tick = now;
    }

    pub fn display(&self, width: usize) -> Vec<String> {
        let inner_width = width.saturating_sub(2);
        let lines = self.render_lines(inner_width);

        let title = if self.active_ifaces.len() == 1 {
            format!("{NETWORK_COLOR}{BOLD}Network ({}){RESET}", self.active_ifaces[0])
        } else {
            format!("{NETWORK_COLOR}{BOLD}Network ({}){RESET}", self.active_ifaces.join(", "))
        };

        let style = BoxStyle {
            color_code: NETWORK_COLOR,
            title,
            width,
        };

        render_box(&lines, &style)
    }

    pub fn render_lines(&self, inner_width: usize) -> Vec<BoxLine> {
        let content_width = inner_width.saturating_sub(2);
        let mut lines = Vec::new();

        let rx_rate_str = format_rate(self.rx_rate_bps);
        let rx_prefix = format!("{BOLD_YELLOW}Down:{RESET} {} ", rx_rate_str);
        let rx_prefix_len = strip_ansi_len(&rx_prefix);
        let rx_bar_width = content_width.saturating_sub(rx_prefix_len).max(5);

        let rx_percent = if self.peak_rx_bps > 0.0 {
            (self.rx_rate_bps / self.peak_rx_bps * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        };
        let rx_bar = render_bar(rx_percent, rx_bar_width, ColorMode::Fixed(CYAN), '░');
        lines.push(BoxLine::Left(format!("{}{}", rx_prefix, rx_bar)));

        let rx_trend_label = format!("{BOLD_YELLOW}Trend: {RESET} ");
        let rx_trend_len = strip_ansi_len(&rx_trend_label);
        let rx_trend_pad = rx_prefix_len.saturating_sub(rx_trend_len);

        let rx_sparkline = render_sparkline(
            &self.rx_history,
            rx_bar_width,
            ColorMode::Fixed(CYAN),
            '-',
        );
        lines.push(BoxLine::Left(format!(
            "{}{}{}",
            rx_trend_label,
            " ".repeat(rx_trend_pad),
            rx_sparkline
        )));

        lines.push(BoxLine::Left(format!(
            "Total: {}  {NETWORK_COLOR}|{RESET}  Peak: {}",
            format_bytes(self.total_rx_bytes),
            format_rate(self.peak_rx_bps)
        )));

        lines.push(BoxLine::Left(String::new()));

        let tx_rate_str = format_rate(self.tx_rate_bps);
        let tx_prefix = format!("{BOLD_YELLOW}Up:  {RESET} {} ", tx_rate_str);
        let tx_prefix_len = strip_ansi_len(&tx_prefix);
        let tx_bar_width = content_width.saturating_sub(tx_prefix_len).max(5);

        let tx_percent = if self.peak_tx_bps > 0.0 {
            (self.tx_rate_bps / self.peak_tx_bps * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        };
        let tx_bar = render_bar(tx_percent, tx_bar_width, ColorMode::Fixed(CYAN), '░');
        lines.push(BoxLine::Left(format!("{}{}", tx_prefix, tx_bar)));

        let tx_trend_label = format!("{BOLD_YELLOW}Trend: {RESET} ");
        let tx_trend_len = strip_ansi_len(&tx_trend_label);
        let tx_trend_pad = tx_prefix_len.saturating_sub(tx_trend_len);

        let tx_sparkline = render_sparkline(
            &self.tx_history,
            tx_bar_width,
            ColorMode::Fixed(CYAN),
            '-',
        );
        lines.push(BoxLine::Left(format!(
            "{}{}{}",
            tx_trend_label,
            " ".repeat(tx_trend_pad),
            tx_sparkline
        )));

        lines.push(BoxLine::Left(format!(
            "Total: {}  {NETWORK_COLOR}|{RESET}  Peak: {}",
            format_bytes(self.total_tx_bytes),
            format_rate(self.peak_tx_bps)
        )));

        lines
    }

    fn record_history_sample(&mut self) {
        let now = Instant::now();
        if now.duration_since(self.last_history_sample) >= self.history_interval {
            self.rx_history.push_back(self.rx_rate_bps / 1024.0);
            if self.rx_history.len() > self.max_history_len {
                self.rx_history.pop_front();
            }

            self.tx_history.push_back(self.tx_rate_bps / 1024.0);
            if self.tx_history.len() > self.max_history_len {
                self.tx_history.pop_front();
            }

            self.last_history_sample = now;
        }
    }
}