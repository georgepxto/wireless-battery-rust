//! Historico de bateria das ultimas 24 h, por dispositivo: alimenta o grafico do cartao
//! de historico e a estimativa de tempo ate acabar / encher.
//! Ideia de krisgfx9/Wireless-Device-Battery-Monitor (GPL-3.0): cartao com grafico e estimativas.
//! Fica num arquivo de texto em %LOCALAPPDATA%\WirelessBattery\history.tsv.

use crate::device::{Reading, Status};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;

/// Quanto tempo o historico guarda.
pub const WINDOW: u64 = 24 * 3600;
/// Com o nivel parado, grava um ponto a cada este tanto (o grafico nao fica com buracos).
const KEEP_ALIVE: u64 = 15 * 60;
/// A estimativa precisa de pelo menos este tempo e esta variacao no trecho atual.
const MIN_SPAN: u64 = 20 * 60;
const MIN_DELTA: u8 = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Sample {
    /// Segundos desde 1970 (UTC).
    pub t: u64,
    pub percent: u8,
    pub charging: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Estimate {
    /// Segundos ate acabar.
    Empty(u64),
    /// Segundos ate encher.
    Full(u64),
}

impl Estimate {
    pub fn label(self) -> String {
        match self {
            Estimate::Empty(s) => format!("cerca de {} restantes", duration(s)),
            Estimate::Full(s) => format!("cheio em cerca de {}", duration(s)),
        }
    }
}

/// "40 min", "3 h", "1 h 20 min", "2 dias".
pub fn duration(secs: u64) -> String {
    let min = secs.div_ceil(60).max(1);
    if min < 60 {
        return format!("{min} min");
    }
    let h = min / 60;
    if h >= 48 {
        return format!("{} dias", h / 24);
    }
    let m = (min % 60) / 10 * 10;
    if h >= 10 || m == 0 {
        format!("{h} h")
    } else {
        format!("{h} h {m} min")
    }
}

#[derive(Default)]
pub struct History {
    devices: HashMap<String, VecDeque<Sample>>,
    names: HashMap<String, String>,
    dirty: bool,
}

impl History {
    /// Registra uma leitura. Grava ponto quando o nivel ou o carregamento muda, ou a cada 15 min.
    pub fn record(&mut self, now: u64, readings: &[Reading]) {
        for r in readings {
            let Status::Battery { percent, charging } = r.status else { continue };
            self.names.insert(r.id.clone(), r.name.clone());
            let s = Sample { t: now, percent, charging };
            let q = self.devices.entry(r.id.clone()).or_default();
            let add = match q.back() {
                None => true,
                Some(last) => last.percent != percent || last.charging != charging || now >= last.t + KEEP_ALIVE,
            };
            if add {
                q.push_back(s);
                self.dirty = true;
            }
        }
        self.prune(now);
    }

    fn prune(&mut self, now: u64) {
        let cutoff = now.saturating_sub(WINDOW);
        for q in self.devices.values_mut() {
            while q.front().is_some_and(|s| s.t < cutoff) {
                q.pop_front();
                self.dirty = true;
            }
        }
        self.devices.retain(|_, q| !q.is_empty());
    }

    pub fn samples(&self, id: &str) -> Vec<Sample> {
        self.devices.get(id).map(|q| q.iter().copied().collect()).unwrap_or_default()
    }

    pub fn clear(&mut self) {
        self.devices.clear();
        self.dirty = true;
    }

    /// Tempo ate acabar (descarregando) ou ate encher (carregando), pela inclinacao do trecho atual.
    pub fn estimate(&self, id: &str) -> Option<Estimate> {
        let q = self.devices.get(id)?;
        let last = *q.back()?;
        // Comeco do trecho atual: mesmo estado de carga e sempre no mesmo sentido.
        let mut first = last;
        for s in q.iter().rev() {
            let same_way = if last.charging { s.percent <= first.percent } else { s.percent >= first.percent };
            if s.charging != last.charging || !same_way {
                break;
            }
            first = *s;
        }
        let span = last.t.checked_sub(first.t)?;
        let delta = first.percent.abs_diff(last.percent);
        if span < MIN_SPAN || delta < MIN_DELTA {
            return None;
        }
        let per_point = span as f64 / f64::from(delta);
        if last.charging {
            (last.percent < 100).then(|| Estimate::Full((f64::from(100 - last.percent) * per_point) as u64))
        } else {
            (last.percent > 0).then(|| Estimate::Empty((f64::from(last.percent) * per_point) as u64))
        }
    }

    // ---- arquivo ----

    pub fn to_text(&self) -> String {
        let mut out = String::new();
        let mut ids: Vec<_> = self.devices.keys().collect();
        ids.sort();
        for id in ids {
            let name = self.names.get(id).map_or("", String::as_str);
            for s in &self.devices[id] {
                out.push_str(&format!("{}\t{}\t{}\t{}\t{}\n", s.t, id, s.percent, u8::from(s.charging), name));
            }
        }
        out
    }

    pub fn from_text(text: &str, now: u64) -> Self {
        let mut h = History::default();
        for line in text.lines() {
            let mut f = line.splitn(5, '\t');
            let (Some(t), Some(id), Some(p), Some(c)) = (f.next(), f.next(), f.next(), f.next()) else { continue };
            let (Ok(t), Ok(percent)) = (t.parse(), p.parse::<u8>()) else { continue };
            if percent > 100 || id.is_empty() {
                continue;
            }
            if let Some(name) = f.next().filter(|n| !n.is_empty()) {
                h.names.insert(id.to_string(), name.to_string());
            }
            h.devices.entry(id.to_string()).or_default().push_back(Sample { t, percent, charging: c == "1" });
        }
        for q in h.devices.values_mut() {
            q.make_contiguous().sort_by_key(|s| s.t);
        }
        h.prune(now);
        h.dirty = false;
        h
    }

    pub fn load() -> Self {
        let text = file().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        Self::from_text(&text, now())
    }

    /// Grava se algo mudou desde a ultima vez.
    pub fn save(&mut self) {
        if !self.dirty {
            return;
        }
        let Some(path) = file() else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, self.to_text()).is_ok() && std::fs::rename(&tmp, &path).is_ok() {
            self.dirty = false;
        }
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn file() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join("WirelessBattery").join("history.tsv"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::Kind;

    fn reading(percent: u8, charging: bool) -> Vec<Reading> {
        vec![Reading { id: "x".into(), name: "Mouse".into(), kind: Kind::Mouse, status: Status::Battery { percent, charging } }]
    }

    #[test]
    fn records_changes_and_keepalive_only() {
        let mut h = History::default();
        h.record(0, &reading(80, false));
        h.record(60, &reading(80, false));
        h.record(120, &reading(79, false));
        h.record(120 + KEEP_ALIVE, &reading(79, false));
        assert_eq!(h.samples("x").len(), 3);
    }

    #[test]
    fn drops_samples_older_than_a_day() {
        let mut h = History::default();
        h.record(0, &reading(80, false));
        h.record(WINDOW + 10, &reading(70, false));
        assert_eq!(h.samples("x").len(), 1);
    }

    #[test]
    fn estimates_time_to_empty_and_full() {
        let mut h = History::default();
        // 1% a cada 10 min descarregando: 50% -> ~500 min.
        for i in 0..6u64 {
            h.record(i * 600, &reading(55 - i as u8, false));
        }
        assert_eq!(h.estimate("x"), Some(Estimate::Empty(50 * 600)));
        // Ligou o cabo: o trecho recomeca e ainda nao da para estimar.
        h.record(4000, &reading(50, true));
        assert_eq!(h.estimate("x"), None);
        for i in 1..=4u64 {
            h.record(4000 + i * 600, &reading(50 + 2 * i as u8, true));
        }
        // 2% a cada 10 min, faltam 42%.
        assert_eq!(h.estimate("x"), Some(Estimate::Full(42 * 300)));
    }

    #[test]
    fn round_trips_through_text() {
        let mut h = History::default();
        h.record(100, &reading(80, false));
        h.record(200, &reading(81, true));
        let back = History::from_text(&h.to_text(), 300);
        assert_eq!(back.samples("x"), h.samples("x"));
    }

    #[test]
    fn durations_read_naturally() {
        assert_eq!(duration(30), "1 min");
        assert_eq!(duration(40 * 60), "40 min");
        assert_eq!(duration(80 * 60), "1 h 20 min");
        assert_eq!(duration(12 * 3600), "12 h");
        assert_eq!(duration(72 * 3600), "3 dias");
    }
}
