//! Cartao de historico: abre com o clique esquerdo no widget e mostra, para cada dispositivo,
//! o nivel atual, a estimativa de tempo e um grafico das ultimas 24 h.
//! Ideia de krisgfx9/Wireless-Device-Battery-Monitor (GPL-3.0): hover card e janela de historico.

use crate::device::Status;
use crate::history::{Estimate, Sample, WINDOW};
use crate::render::LOW_BATTERY;
use crate::wide;
use std::cell::RefCell;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::time::Instant;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// O que o cartao mostra de um dispositivo.
pub struct Entry {
    pub name: String,
    pub status: Status,
    pub accent: Option<u32>,
    pub samples: Vec<Sample>,
    pub estimate: Option<Estimate>,
}

/// Dois pontos mais distantes que isto ficam separados no grafico (aparelho desligado, app fechado).
const GAP: u64 = 40 * 60;

struct Palette {
    bg: u32,
    fg: u32,
    dim: u32,
    plot_bg: u32,
    grid: u32,
    line: u32,
    green: u32,
    red: u32,
}

fn palette(light: bool) -> Palette {
    if light {
        Palette { bg: 0xF9F9F9, fg: 0x1A1A1A, dim: 0x5F5F5F, plot_bg: 0xEFEFEF, grid: 0xDADADA, line: 0x005FB8, green: 0x0F7B0F, red: 0xC42B1C }
    } else {
        Palette { bg: 0x2B2B2B, fg: 0xFFFFFF, dim: 0xA0A0A0, plot_bg: 0x232323, grid: 0x3C3C3C, line: 0x60CDFF, green: 0x6CCB5F, red: 0xFF6B6B }
    }
}

/// Texto da segunda linha: estado e estimativa.
fn detail(e: &Entry) -> String {
    let est = e.estimate.map(Estimate::label);
    match e.status {
        Status::Battery { charging: true, .. } => match est {
            Some(t) => format!("Carregando · {t}"),
            None => "Carregando".to_string(),
        },
        Status::Battery { .. } => est.unwrap_or_else(|| "Estimativa depois de algum uso".to_string()),
        Status::ChargingNoLevel => "Carregando · o aparelho não informa o nível".to_string(),
        Status::NotConnected => "Desconectado".to_string(),
    }
}

/// Desenha o cartao num bitmap opaco e entrega DC, tamanho e pixels (0x00RRGGBB) ao `sink`.
pub unsafe fn render(entries: &[Entry], dpi: u32, light: bool, now: u64, sink: impl FnOnce(HDC, i32, i32, &mut [u32])) -> (i32, i32) {
    let s = |v: i32| v * dpi as i32 / 96;
    let p = palette(light);
    let (pad, width) = (s(16), s(344));
    let plot_w = width - 2 * pad;
    let (name_h, detail_h, plot_h, axis_h, gap) = (s(20), s(18), s(52), s(16), s(12));
    let block = name_h + detail_h + s(8) + plot_h + axis_h;
    let header_h = s(30);
    let body = if entries.is_empty() { s(40) } else { entries.len() as i32 * block + (entries.len() as i32 - 1) * gap };
    let height = header_h + body + pad;

    let screen = GetDC(null_mut());
    let dc = CreateCompatibleDC(screen);
    ReleaseDC(null_mut(), screen);
    let mut bmi: BITMAPINFO = zeroed();
    bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = width;
    bmi.bmiHeader.biHeight = -height; // de cima para baixo
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    let mut bits: *mut core::ffi::c_void = null_mut();
    let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if bmp.is_null() || bits.is_null() {
        DeleteDC(dc);
        return (0, 0);
    }
    let old_bmp = SelectObject(dc, bmp);
    let px = std::slice::from_raw_parts_mut(bits as *mut u32, (width * height) as usize);
    px.fill(p.bg);

    SetBkMode(dc, TRANSPARENT as _);
    let f_title = font("Segoe UI Variable Text", s(14), FW_SEMIBOLD);
    let f_text = font("Segoe UI Variable Text", s(12), FW_NORMAL);
    let f_small = font("Segoe UI Variable Text", s(11), FW_NORMAL);
    let old_font = SelectObject(dc, f_small);

    text(dc, "Bateria nas últimas 24 h", pad, s(10), p.dim, false, width - pad);
    GdiFlush();
    if entries.is_empty() {
        SelectObject(dc, f_text);
        text(dc, "Nenhum dispositivo conectado", pad, header_h + s(8), p.dim, false, width - pad);
    }

    let mut y = header_h;
    let mut plots = Vec::new();
    for e in entries {
        let (level, low) = match e.status {
            Status::Battery { percent, charging } => (format!("{percent}%"), percent <= LOW_BATTERY && !charging),
            Status::ChargingNoLevel => ("—".to_string(), false),
            Status::NotConnected => ("—".to_string(), false),
        };
        SelectObject(dc, f_title);
        let level_w = text_width(dc, &level);
        text(dc, &e.name, pad, y, p.fg, false, width - pad - level_w - s(12));
        text(dc, &level, width - pad, y, if low { p.red } else { p.fg }, true, width - pad);
        SelectObject(dc, f_text);
        text(dc, &detail(e), pad, y + name_h, p.dim, false, width - pad);

        let top = y + name_h + detail_h + s(8);
        SelectObject(dc, f_small);
        let axis_y = top + plot_h + s(2);
        text(dc, "24 h atrás", pad, axis_y, p.dim, false, width - pad);
        let mid = "12 h";
        text(dc, mid, pad + (plot_w - text_width(dc, mid)) / 2, axis_y, p.dim, false, width - pad);
        text(dc, "agora", width - pad, axis_y, p.dim, true, width - pad);
        let rect = RECT { left: pad, top, right: pad + plot_w, bottom: top + plot_h };
        GdiFlush();
        fill_rect(px, width, &rect, p.plot_bg);
        plots.push((rect, e));
        if e.samples.is_empty() {
            SelectObject(dc, f_text);
            let note = "Sem histórico ainda";
            text(dc, note, pad + (plot_w - text_width(dc, note)) / 2, top + (plot_h - s(16)) / 2, p.dim, false, width - pad);
        }
        y += block + gap;
    }
    GdiFlush();

    // Graficos direto nos pixels: o GDI nao suaviza linhas.
    for (r, e) in &plots {
        if e.samples.is_empty() {
            continue;
        }
        let gy = r.top + (r.bottom - r.top) / 2; // linha dos 50%
        fill_rect(px, width, &RECT { left: r.left, top: gy, right: r.right, bottom: gy + s(1).max(1) }, p.grid);
        let accent = e.accent.unwrap_or(p.line);
        plot(px, width, r, &e.samples, now, accent, p.green, s(2) as f32 * 0.75);
    }

    sink(dc, width, height, px);

    SelectObject(dc, old_font);
    for f in [f_title, f_text, f_small] {
        DeleteObject(f);
    }
    SelectObject(dc, old_bmp);
    DeleteObject(bmp);
    DeleteDC(dc);
    (width, height)
}

fn blend(dst: u32, src: u32, a: f32) -> u32 {
    let a = a.clamp(0.0, 1.0);
    let ch = |sh: u32| {
        let d = ((dst >> sh) & 0xFF) as f32;
        let s = ((src >> sh) & 0xFF) as f32;
        ((d + (s - d) * a).round() as u32) << sh
    };
    ch(16) | ch(8) | ch(0)
}

fn fill_rect(px: &mut [u32], width: i32, r: &RECT, color: u32) {
    let height = px.len() as i32 / width;
    for y in r.top.max(0)..r.bottom.min(height) {
        for x in r.left.max(0)..r.right.min(width) {
            px[(y * width + x) as usize] = color;
        }
    }
}

type Pt = (f32, f32);

/// Linha suavizada do nivel (verde nos trechos carregando) com a area embaixo levemente pintada.
#[allow(clippy::too_many_arguments)]
fn plot(px: &mut [u32], width: i32, r: &RECT, samples: &[Sample], now: u64, line: u32, charging: u32, thick: f32) {
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    let inset = thick + 1.0;
    let start = now.saturating_sub(WINDOW);
    let to_xy = |s: &Sample| {
        let x = r.left as f32 + (s.t.saturating_sub(start) as f32 / WINDOW as f32).min(1.0) * (w - 1.0);
        let y = r.top as f32 + inset + (1.0 - f32::from(s.percent) / 100.0) * (h - 2.0 * inset);
        (x, y)
    };
    // Trechos continuos; o ultimo ponto se estende ate "agora" se for recente.
    let mut segs: Vec<(Pt, Pt, bool)> = Vec::new();
    for pair in samples.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if b.t.saturating_sub(a.t) > GAP {
            continue;
        }
        let (pa, pb) = (to_xy(&a), to_xy(&b));
        // Degrau: mantem o nivel ate a proxima leitura.
        let corner = (pb.0, pa.1);
        segs.push((pa, corner, a.charging));
        segs.push((corner, pb, b.charging));
    }
    if let Some(last) = samples.last().filter(|s| now.saturating_sub(s.t) <= GAP) {
        let pa = to_xy(last);
        segs.push((pa, (r.right as f32 - 1.0, pa.1), last.charging));
    }
    if segs.is_empty() {
        if let Some(only) = samples.last() {
            let p = to_xy(only);
            segs.push((p, (p.0 + 0.01, p.1), only.charging));
        }
    }

    // Area: o topo de cada coluna vem do trecho horizontal que passa por ela.
    let cols = (r.right - r.left).max(0) as usize;
    let mut top: Vec<Option<f32>> = vec![None; cols];
    for &(a, b, _) in &segs {
        if (a.1 - b.1).abs() > 0.01 {
            continue; // trecho vertical
        }
        let x0 = (a.0.min(b.0).floor() as i32 - r.left).max(0) as usize;
        let x1 = ((a.0.max(b.0).ceil() as i32 - r.left).max(0) as usize).min(cols.saturating_sub(1));
        for t in top.iter_mut().take(x1 + 1).skip(x0) {
            *t = Some(t.map_or(a.1, |v: f32| v.min(a.1)));
        }
    }
    for (i, t) in top.iter().enumerate() {
        let Some(y0) = *t else { continue };
        let x = r.left + i as i32;
        for y in (y0.round() as i32).max(r.top)..r.bottom {
            let k = (y * width + x) as usize;
            if k < px.len() {
                px[k] = blend(px[k], line, 0.16);
            }
        }
    }
    for &(a, b, ch) in &segs {
        stroke(px, width, a, b, thick, if ch { charging } else { line });
    }
}

/// Segmento com borda suave: cobertura pela distancia ate a reta.
fn stroke(px: &mut [u32], width: i32, a: (f32, f32), b: (f32, f32), thick: f32, color: u32) {
    let height = px.len() as i32 / width;
    let rad = thick / 2.0;
    let (minx, maxx) = ((a.0.min(b.0) - rad - 1.0).floor() as i32, (a.0.max(b.0) + rad + 1.0).ceil() as i32);
    let (miny, maxy) = ((a.1.min(b.1) - rad - 1.0).floor() as i32, (a.1.max(b.1) + rad + 1.0).ceil() as i32);
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = (dx * dx + dy * dy).max(1e-6);
    for y in miny.max(0)..maxy.min(height) {
        for x in minx.max(0)..maxx.min(width) {
            let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
            let t = (((cx - a.0) * dx + (cy - a.1) * dy) / len2).clamp(0.0, 1.0);
            let (qx, qy) = (a.0 + t * dx - cx, a.1 + t * dy - cy);
            let d = (qx * qx + qy * qy).sqrt();
            let cov = (rad + 0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                let i = (y * width + x) as usize;
                px[i] = blend(px[i], color, cov);
            }
        }
    }
}

unsafe fn font(face: &str, height: i32, weight: u32) -> HFONT {
    let mut lf: LOGFONTW = zeroed();
    lf.lfHeight = -height;
    lf.lfWeight = weight as _;
    lf.lfQuality = CLEARTYPE_QUALITY as _;
    for (dst, src) in lf.lfFaceName.iter_mut().zip(face.encode_utf16().take(31)) {
        *dst = src;
    }
    CreateFontIndirectW(&lf)
}

unsafe fn text_width(dc: HDC, t: &str) -> i32 {
    let w = wide(t);
    let mut size: SIZE = zeroed();
    GetTextExtentPoint32W(dc, w.as_ptr(), (w.len() - 1) as i32, &mut size);
    size.cx
}

/// Texto numa linha, cortado com reticencias. `right_align`: `x` e a borda direita.
unsafe fn text(dc: HDC, t: &str, x: i32, y: i32, color: u32, right_align: bool, limit: i32) {
    // COLORREF e 0x00BBGGRR.
    SetTextColor(dc, ((color & 0xFF) << 16) | (color & 0xFF00) | ((color >> 16) & 0xFF));
    let mut w = wide(t);
    let mut r = if right_align { RECT { left: 0, top: y, right: x, bottom: y + 400 } } else { RECT { left: x, top: y, right: limit, bottom: y + 400 } };
    let flags = DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS | if right_align { DT_RIGHT } else { DT_LEFT };
    DrawTextW(dc, w.as_mut_ptr(), (w.len() - 1) as i32, &mut r, flags);
}

// ---- janela ----

struct State {
    hwnd: HWND,
    size: (i32, i32),
    pixels: Vec<u32>,
    closed_at: Option<Instant>,
}

thread_local! {
    static STATE: RefCell<State> = const { RefCell::new(State { hwnd: null_mut(), size: (0, 0), pixels: Vec::new(), closed_at: None }) };
}

/// Abre o cartao perto de `anchor` (o widget). Clicar de novo com ele aberto fecha.
pub unsafe fn toggle(anchor: RECT, entries: &[Entry], dpi: u32, light: bool) {
    let (open, recently_closed) = STATE.with_borrow(|s| {
        (!s.hwnd.is_null() && IsWindow(s.hwnd) != 0, s.closed_at.is_some_and(|t| t.elapsed().as_millis() < 300))
    });
    if open {
        close();
        return;
    }
    if recently_closed {
        return; // o clique que tirou o foco do cartao foi este mesmo
    }

    let mut pixels = Vec::new();
    let (w, h) = render(entries, dpi, light, crate::history::now(), |_, _, _, px| pixels = px.to_vec());
    if w == 0 {
        return;
    }

    let hinst = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(null());
    let class = wide("WirelessBatteryCard");
    let wc = WNDCLASSW {
        style: CS_DROPSHADOW,
        lpfnWndProc: Some(card_proc),
        hInstance: hinst,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        lpszClassName: class.as_ptr(),
        ..zeroed()
    };
    RegisterClassW(&wc); // falha sem problema se ja existe

    let (x, y) = position(anchor, w, h, dpi);
    let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, class.as_ptr(), null(), WS_POPUP, x, y, w, h, null_mut(), null_mut(), hinst, null());
    if hwnd.is_null() {
        return;
    }
    // Cantos arredondados do Windows 11 (ignorado no 10).
    let round: u32 = 2; // DWMWCP_ROUND
    DwmSetWindowAttribute(hwnd, 33, &round as *const u32 as *const _, 4);
    STATE.with_borrow_mut(|s| {
        s.hwnd = hwnd;
        s.size = (w, h);
        s.pixels = pixels;
    });
    ShowWindow(hwnd, SW_SHOW);
    SetForegroundWindow(hwnd);
}

/// Acima do widget numa barra embaixo; abaixo numa barra em cima; ao lado numa barra vertical.
unsafe fn position(anchor: RECT, w: i32, h: i32, dpi: u32) -> (i32, i32) {
    let margin = 8 * dpi as i32 / 96;
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    let mon = MonitorFromRect(&anchor, MONITOR_DEFAULTTONEAREST);
    GetMonitorInfoW(mon, &mut mi);
    let work = mi.rcWork;
    let (mut x, mut y) = (anchor.right - w, anchor.top - h - margin);
    if anchor.top >= work.bottom - margin {
        // barra embaixo: ja esta certo
    } else if anchor.bottom <= work.top + margin {
        y = anchor.bottom + margin;
    } else if anchor.left >= work.right - margin {
        x = anchor.left - w - margin;
        y = anchor.bottom - h;
    } else if anchor.right <= work.left + margin {
        x = anchor.right + margin;
        y = anchor.bottom - h;
    }
    x = x.clamp(work.left + margin, (work.right - w - margin).max(work.left));
    y = y.clamp(work.top + margin, (work.bottom - h - margin).max(work.top));
    (x, y)
}

pub unsafe fn close() {
    let hwnd = STATE.with_borrow(|s| s.hwnd);
    if !hwnd.is_null() && IsWindow(hwnd) != 0 {
        DestroyWindow(hwnd);
    }
}

unsafe extern "system" fn card_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            STATE.with_borrow(|s| {
                let (w, h) = s.size;
                let mut bmi: BITMAPINFO = zeroed();
                bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
                bmi.bmiHeader.biWidth = w;
                bmi.bmiHeader.biHeight = -h;
                bmi.bmiHeader.biPlanes = 1;
                bmi.bmiHeader.biBitCount = 32;
                if s.pixels.len() == (w * h) as usize {
                    SetDIBitsToDevice(dc, 0, 0, w as u32, h as u32, 0, 0, 0, h as u32, s.pixels.as_ptr() as *const _, &bmi, DIB_RGB_COLORS);
                }
            });
            EndPaint(hwnd, &ps);
            0
        }
        WM_ACTIVATE if (wp & 0xFFFF) as u32 == WA_INACTIVE => {
            DestroyWindow(hwnd);
            0
        }
        WM_KEYDOWN if wp == VK_ESCAPE as usize => {
            DestroyWindow(hwnd);
            0
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            STATE.with_borrow_mut(|s| {
                s.hwnd = null_mut();
                s.pixels = Vec::new();
                s.closed_at = Some(Instant::now());
            });
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
