//! Janelas. Adaptado de renanleonel/windows-taskbar-battery (MIT).
//!
//! - Uma janela oculta "controller" recebe os avisos do sistema (TaskbarCreated quando o
//!   Explorer reinicia, troca de tema, dispositivo plugado), guarda o timer e abre o menu.
//! - O widget visivel e uma janela filha transparente da barra de tarefas (Shell_TrayWnd),
//!   logo a esquerda da area de notificacao. Morre junto com o Explorer e e recriado.
//! - Uma thread de leitura varre os dispositivos e avisa o controller com WM_APP_UPDATE.

use crate::device::{Kind, Reading, Status};
use crate::scan::Scanner;
use crate::settings::{self, Display};
use crate::history::History;
use crate::{card, init_com, notify, render, update, wide};
use std::cell::RefCell;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, SetProcessWorkingSetSize};
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WM_APP_UPDATE: u32 = WM_APP + 1;
const WM_APP_MENU: u32 = WM_APP + 2;
/// A atualizacao foi instalada e o novo executavel ja abriu: fecha este.
const WM_APP_QUIT: u32 = WM_APP + 3;
const WM_APP_CARD: u32 = WM_APP + 4;
const TIMER_PLACE: usize = 1;
/// WM_POWERBROADCAST: voltou da suspensao/hibernacao.
const PBT_APMRESUMEAUTOMATIC: usize = 0x12;

const CMD_REFRESH: usize = 1;
const CMD_AUTOSTART: usize = 2;
const CMD_EXIT: usize = 3;
const CMD_ALERTS: usize = 4;
const CMD_SHOW_ALL: usize = 5;
const CMD_UPDATE: usize = 6;
const CMD_BRANDS: usize = 7;
const CMD_IDLE_PAUSE: usize = 8;
const CMD_CHARGE_ALERT: usize = 9;
const CMD_CLEAR_HISTORY: usize = 10;
/// Marcar/desmarcar dispositivo no modo "todos".
const CMD_TOGGLE_BASE: usize = 100;
/// "Somente este dispositivo".
const CMD_ONLY_BASE: usize = 200;

/// HID e controles: a cada 60 s. O Bluetooth e lido a cada 3 ciclos (ver scan.rs).
/// A bateria muda devagar; plugar/remover algo ou voltar da suspensao forca uma leitura.
const POLL: Duration = Duration::from_secs(60);
/// Com jogo ou outro app em tela cheia nao ha leitura nenhuma; confere a cada 10 s se saiu.
const PAUSED_CHECK: Duration = Duration::from_secs(10);

static READINGS: Mutex<Option<Vec<Reading>>> = Mutex::new(None);
static WAKE: OnceLock<Sender<()>> = OnceLock::new();
/// Historico de 24 h: a thread de leitura grava, a interface le para o cartao e a dica.
static HISTORY: Mutex<Option<History>> = Mutex::new(None);
/// `--demo`: leituras falsas cobrindo todos os estados visuais.
pub static DEMO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

struct App {
    controller: HWND,
    widget: HWND,
    tooltip: HWND,
    taskbar_created: u32,
    light: bool,
    /// Tamanho do widget desenhado; (0, 0) quando nao ha nada para mostrar.
    size: (i32, i32),
    /// Disposicao da barra para a qual o bitmap atual foi desenhado.
    layout: Option<render::Layout>,
}

thread_local! {
    static APP: RefCell<App> = const {
        RefCell::new(App {
            controller: null_mut(),
            widget: null_mut(),
            tooltip: null_mut(),
            taskbar_created: 0,
            light: false,
            size: (0, 0),
            layout: None,
        })
    };
}

/// Emprestimos curtos; nunca segure um durante uma chamada Win32 que despacha mensagens.
fn with<R>(f: impl FnOnce(&mut App) -> R) -> R {
    APP.with(|a| f(&mut a.borrow_mut()))
}

pub fn run() {
    unsafe {
        let mutex_name = wide(r"Local\WirelessBatteryTray");
        // Depois de uma atualizacao, a versao antiga ainda pode estar fechando.
        let updated = std::env::args().any(|a| a == "--updated");
        let mut tries = if updated { 50 } else { 1 };
        loop {
            let m = CreateMutexW(null(), 0, mutex_name.as_ptr());
            if GetLastError() != ERROR_ALREADY_EXISTS {
                break;
            }
            tries -= 1;
            if tries == 0 {
                return; // ja esta rodando
            }
            CloseHandle(m);
            std::thread::sleep(Duration::from_millis(200));
        }
        update::cleanup();
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        settings::refresh_autostart_path();
        settings::register_app_id();

        let hinst = GetModuleHandleW(null());
        let ctrl_class = wide("WirelessBatteryController");
        register(hinst, &ctrl_class, controller_proc);
        register(hinst, &wide("WirelessBatteryWidget"), widget_proc);

        let taskbar_created = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
        let controller = CreateWindowExW(
            WS_EX_TOOLWINDOW, ctrl_class.as_ptr(), ctrl_class.as_ptr(), WS_POPUP,
            0, 0, 0, 0, null_mut(), null_mut(), hinst, null(),
        );
        with(|a| {
            a.controller = controller;
            a.taskbar_created = taskbar_created;
            a.light = settings::light_theme();
        });

        let (tx, rx) = mpsc::channel();
        let _ = WAKE.set(tx);
        let controller_addr = controller as usize;
        std::thread::spawn(move || worker(controller_addr, rx));

        ensure_widget();
        SetTimer(controller, TIMER_PLACE, 1000, None);

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

unsafe fn register(hinst: HINSTANCE, class: &[u16], proc_: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT) {
    let wc = WNDCLASSW {
        lpfnWndProc: Some(proc_),
        hInstance: hinst,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        lpszClassName: class.as_ptr(),
        ..zeroed()
    };
    RegisterClassW(&wc);
}

pub(crate) fn demo_readings() -> Vec<Reading> {
    let r = |id: &str, name: &str, kind, status| Reading { id: id.into(), name: name.into(), kind, status };
    vec![
        r("demo:headset", "MCHOSE V9 Pro", Kind::Headset, Status::Battery { percent: 64, charging: true }),
        r("demo:earbuds", "AirPods Pro", Kind::Earbuds, Status::Battery { percent: 12, charging: false }),
        r("logi:demo", "PRO X SUPERLIGHT 2", Kind::Mouse, Status::Battery { percent: 87, charging: false }),
        r("demo:keyboard", "AULA F75", Kind::Keyboard, Status::Battery { percent: 45, charging: false }),
        r("demo:gamepad", "Xbox Wireless Controller", Kind::Gamepad, Status::ChargingNoLevel),
    ]
}

/// Historico de mentira para o --demo e as imagens: um dia de uso de cada aparelho.
pub(crate) fn demo_history(readings: &[Reading], now: u64) -> History {
    let mut h = History::default();
    let start = now - crate::history::WINDOW + 600;
    for r in readings {
        let Status::Battery { percent: end, charging: end_charging } = r.status else { continue };
        let seed = r.name.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(u32::from(b)));
        // Descarrega ate o meio do dia, carrega um pouco e volta a descarregar ate o valor de agora.
        let low = 15 + (seed % 20) as i32;
        let mut t = start;
        while t <= now {
            let f = (t - start) as f64 / (now - start) as f64;
            let (p, ch) = if f < 0.45 {
                (95.0 - (95.0 - low as f64) * f / 0.45, false)
            } else if f < 0.6 {
                (low as f64 + (100.0 - low as f64) * (f - 0.45) / 0.15, true)
            } else {
                let tail = (f - 0.6) / 0.4;
                (100.0 - (100.0 - f64::from(end)) * tail, end_charging && tail > 0.9)
            };
            let status = Status::Battery { percent: p.round().clamp(0.0, 100.0) as u8, charging: ch };
            h.record(t, &[Reading { status, ..r.clone() }]);
            t += 600;
        }
    }
    h
}

fn worker(controller: usize, rx: Receiver<()>) {
    if DEMO.load(std::sync::atomic::Ordering::Relaxed) {
        let readings = demo_readings();
        *HISTORY.lock().unwrap() = Some(demo_history(&readings, crate::history::now()));
        *READINGS.lock().unwrap() = Some(readings);
        unsafe { PostMessageW(controller as HWND, WM_APP_UPDATE, 0, 0) };
        return;
    }
    init_com();
    *HISTORY.lock().unwrap() = Some(History::load());
    let mut scanner = Scanner::new();
    let mut alerts = notify::LowBatteryAlerts::default();
    // Windows.Gaming.Input so preenche a lista de controles depois do primeiro uso:
    // a segunda leitura sai em 3 s para o controle aparecer logo.
    let mut wait = Duration::from_secs(3);
    let mut forced = true;
    let mut was_paused = false;
    loop {
        let paused = fullscreen_app() || (settings::idle_pause_enabled() && user_idle());
        if paused {
            // Nada de HID nem Bluetooth enquanto o jogo roda (a barra fica escondida mesmo) ou, se a
            // opcao estiver ligada, enquanto ninguem usa o PC: os aparelhos podem dormir em paz.
            wait = PAUSED_CHECK;
        } else {
            // Saiu do jogo: le na hora, incluindo o Bluetooth.
            let readings = scanner.scan(forced || was_paused);
            alerts.check(&readings);
            if let Some(h) = HISTORY.lock().unwrap().as_mut() {
                h.record(crate::history::now(), &readings);
                h.save();
            }
            *READINGS.lock().unwrap() = Some(readings);
            unsafe { PostMessageW(controller as HWND, WM_APP_UPDATE, 0, 0) };
            trim_working_set();
            if was_paused {
                wait = POLL;
            }
        }
        was_paused = paused;

        forced = match rx.recv_timeout(wait) {
            Ok(()) => {
                // Eventos de dispositivo chegam em rajadas: espera assentar e le uma vez.
                std::thread::sleep(Duration::from_millis(1500));
                while rx.try_recv().is_ok() {}
                true
            }
            Err(RecvTimeoutError::Timeout) => false,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if !paused {
            wait = POLL;
        }
    }
}

/// O app fica parado entre as leituras: devolve a memoria ao Windows ate a proxima.
/// As paginas vao para a lista de espera e voltam rapido quando usadas.
/// (renanleonel/windows-taskbar-battery, MIT)
fn trim_working_set() {
    unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
}

/// Sem teclado nem mouse ha 5 minutos. (krisgfx9 b51e97c, opcional como la)
fn user_idle() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    if unsafe { GetLastInputInfo(&mut info) } == 0 {
        return false;
    }
    let now = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount() };
    now.wrapping_sub(info.dwTime) >= 5 * 60 * 1000
}

/// Jogo em tela cheia (exclusiva ou sem bordas), apresentacao ou outro app em tela cheia.
fn fullscreen_app() -> bool {
    let mut state = 0;
    let ok = unsafe { SHQueryUserNotificationState(&mut state) } == 0;
    ok && matches!(state, QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE)
}

fn wake() {
    if let Some(tx) = WAKE.get() {
        let _ = tx.send(());
    }
}

fn readings() -> Vec<Reading> {
    READINGS.lock().unwrap().clone().unwrap_or_default()
}

/// O que vai para a barra, conforme o modo escolhido no menu.
fn shown(all: Vec<Reading>) -> Vec<Reading> {
    match settings::display() {
        Display::All => {
            let hidden = settings::hidden_devices();
            all.into_iter().filter(|r| !hidden.contains(&r.id) && r.status != Status::NotConnected).collect()
        }
        // No modo "somente um", o dispositivo fica na barra mesmo desconectado ("—"),
        // para nao sumir sem explicacao.
        Display::Only(id) => all.into_iter().filter(|r| r.id == id).collect(),
    }
}

unsafe fn find_tray() -> HWND {
    FindWindowW(wide("Shell_TrayWnd").as_ptr(), null())
}

unsafe fn ensure_widget() {
    let widget = with(|a| a.widget);
    if !widget.is_null() && IsWindow(widget) != 0 {
        return;
    }
    let tray = find_tray();
    if tray.is_null() {
        return; // Explorer ainda nao subiu; o timer tenta de novo.
    }
    let class = wide("WirelessBatteryWidget");
    let w = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        class.as_ptr(), null(), WS_CHILD | WS_CLIPSIBLINGS,
        0, 0, 1, 1, tray, null_mut(), GetModuleHandleW(null()), null(),
    );
    let (controller, old_tip) = with(|a| (a.controller, a.tooltip));
    if !old_tip.is_null() {
        DestroyWindow(old_tip); // a ferramenta dele era o widget antigo (morto)
    }
    let tip = if w.is_null() { null_mut() } else { create_tooltip(controller, w) };
    with(|a| {
        a.widget = w;
        a.tooltip = tip;
        a.size = (0, 0);
        a.layout = None;
    });
    redraw();
}

/// Dica ao passar o mouse: nome completo e estado de cada dispositivo.
unsafe fn create_tooltip(owner: HWND, widget: HWND) -> HWND {
    let icc = INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_WIN95_CLASSES };
    InitCommonControlsEx(&icc);
    let tip = CreateWindowExW(
        WS_EX_TOPMOST, wide("tooltips_class32").as_ptr(), null(), WS_POPUP | TTS_NOPREFIX | TTS_ALWAYSTIP,
        CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT,
        owner, null_mut(), GetModuleHandleW(null()), null(),
    );
    if tip.is_null() {
        return tip;
    }
    let mut text = wide("");
    let mut ti = tool_info(widget, owner, &mut text);
    SendMessageW(tip, TTM_ADDTOOLW, 0, &mut ti as *mut _ as LPARAM);
    SendMessageW(tip, TTM_SETMAXTIPWIDTH, 0, 600); // habilita varias linhas
    tip
}

unsafe fn tool_info(widget: HWND, owner: HWND, text: &mut [u16]) -> TTTOOLINFOW {
    let mut ti: TTTOOLINFOW = zeroed();
    ti.cbSize = size_of::<TTTOOLINFOW>() as u32;
    ti.uFlags = TTF_IDISHWND | TTF_SUBCLASS;
    ti.hwnd = owner;
    ti.uId = widget as usize;
    ti.lpszText = text.as_mut_ptr();
    ti
}

unsafe fn set_tooltip_text(lines: &[String]) {
    let (tip, widget, controller) = with(|a| (a.tooltip, a.widget, a.controller));
    if tip.is_null() {
        return;
    }
    let mut text = wide(&lines.join("\r\n"));
    let ti = tool_info(widget, controller, &mut text);
    SendMessageW(tip, TTM_UPDATETIPTEXTW, 0, &ti as *const _ as LPARAM);
}

unsafe fn redraw() {
    let (widget, light) = with(|a| (a.widget, a.light));
    if widget.is_null() || IsWindow(widget) == 0 {
        return;
    }
    let tray = find_tray();
    if tray.is_null() {
        return;
    }
    let layout = taskbar_layout(tray);
    let dpi = GetDpiForWindow(tray).max(96);
    let shown = shown(readings());
    let estimates: Vec<_> = {
        let h = HISTORY.lock().unwrap();
        shown.iter().map(|r| h.as_ref().and_then(|h| h.estimate(&r.id))).collect()
    };
    let lines: Vec<_> = shown
        .iter()
        .zip(&estimates)
        .map(|(r, e)| match e {
            Some(e) => format!("{}: {} · {}", r.name, r.status, e.label()),
            None => format!("{}: {}", r.name, r.status),
        })
        .collect();
    set_tooltip_text(&lines);
    let brands = settings::brand_colors_enabled();
    let items: Vec<_> = shown.iter().map(|r| (r.kind, r.status, accent(r, brands, light))).collect();
    let size = if items.is_empty() { (0, 0) } else { render::draw(widget, &items, dpi, layout, light) };
    with(|a| {
        a.size = size;
        a.layout = Some(layout);
    });
    place();
}

fn accent(r: &Reading, on: bool, light: bool) -> Option<u32> {
    if !on {
        return None;
    }
    crate::brands::brand_of(&r.id, &r.name, r.kind).map(|b| b.color(light))
}

/// Barra presa a esquerda/direita e mais alta que larga: o widget vira uma coluna.
unsafe fn taskbar_layout(tray: HWND) -> render::Layout {
    let mut tr: RECT = zeroed();
    GetWindowRect(tray, &mut tr);
    let (w, h) = (tr.right - tr.left, tr.bottom - tr.top);
    if h > w {
        render::Layout::Column { width: w }
    } else {
        render::Layout::Row { height: h }
    }
}

/// Mantem o widget junto da area de notificacao (a esquerda dela numa barra horizontal, acima
/// numa vertical) e acima do conteudo XAML da barra.
unsafe fn place() {
    let (widget, (width, height), rendered) = with(|a| (a.widget, a.size, a.layout));
    if widget.is_null() || IsWindow(widget) == 0 {
        return;
    }
    let tray = find_tray();
    if tray.is_null() {
        return;
    }
    // A barra mudou de borda ou de tamanho: o bitmap foi desenhado para o formato antigo.
    if rendered != Some(taskbar_layout(tray)) {
        redraw(); // grava a disposicao nova e volta aqui
        return;
    }
    if width == 0 {
        ShowWindow(widget, SW_HIDE); // nada para mostrar
        return;
    }
    let mut tr: RECT = zeroed();
    GetWindowRect(tray, &mut tr);
    let mut nr: RECT = zeroed();
    let notify = FindWindowExW(tray, null_mut(), wide("TrayNotifyWnd").as_ptr(), null());
    let has_notify = !notify.is_null() && GetWindowRect(notify, &mut nr) != 0 && nr.right > nr.left;
    let margin = 4 * GetDpiForWindow(tray).max(96) as i32 / 96;
    let (x, y) = match rendered {
        Some(render::Layout::Column { .. }) => {
            let bottom = if has_notify { nr.top } else { tr.bottom };
            (0, bottom - tr.top - height - margin)
        }
        _ => {
            let right = if has_notify { nr.left } else { tr.right };
            (right - tr.left - width - margin, 0)
        }
    };

    let mut cur: RECT = zeroed();
    GetWindowRect(widget, &mut cur);
    let moved = cur.left - tr.left != x || cur.top - tr.top != y || cur.right - cur.left != width || cur.bottom - cur.top != height;
    let on_top = GetWindow(tray, GW_CHILD) == widget;
    if moved || !on_top || IsWindowVisible(widget) == 0 {
        SetWindowPos(widget, HWND_TOP, x, y, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
}

unsafe fn show_menu(hwnd: HWND) {
    let devices = readings();
    let hidden = settings::hidden_devices();
    let display = settings::display();
    let menu = CreatePopupMenu();
    let submenu = CreatePopupMenu();
    let mut labels = Vec::new(); // mantem os buffers UTF-16 vivos enquanto o menu existe
    let mut add = |m: HMENU, flags: u32, id: usize, text: &str| {
        let t = wide(text);
        AppendMenuW(m, flags, id, t.as_ptr());
        labels.push(t);
    };
    let checked = |on: bool| if on { MF_CHECKED } else { MF_UNCHECKED };

    // Lista: marcado = aparece na barra no modo "todos".
    for (i, r) in devices.iter().enumerate() {
        let label = format!("{}  —  {}", r.name, r.status).replace('&', "&&");
        add(menu, MF_STRING | checked(!hidden.contains(&r.id)), CMD_TOGGLE_BASE + i, &label);
    }
    if devices.is_empty() {
        add(menu, MF_STRING | MF_GRAYED, 0, "Nenhum dispositivo encontrado");
    }
    AppendMenuW(menu, MF_SEPARATOR, 0, null());

    // Submenu "Mostrar na barra": todos ou somente um.
    add(submenu, MF_STRING, CMD_SHOW_ALL, "Todos os dispositivos");
    if !devices.is_empty() {
        AppendMenuW(submenu, MF_SEPARATOR, 0, null());
    }
    for (i, r) in devices.iter().enumerate() {
        add(submenu, MF_STRING, CMD_ONLY_BASE + i, &format!("Somente {}", r.name).replace('&', "&&"));
    }
    let selected = match &display {
        Display::All => CMD_SHOW_ALL,
        Display::Only(id) => devices.iter().position(|r| &r.id == id).map_or(0, |i| CMD_ONLY_BASE + i),
    };
    if selected != 0 {
        let last = CMD_ONLY_BASE + devices.len().saturating_sub(1);
        CheckMenuRadioItem(submenu, CMD_SHOW_ALL as u32, last.max(CMD_SHOW_ALL) as u32, selected as u32, MF_BYCOMMAND);
    }
    add(menu, MF_STRING | MF_POPUP, submenu as usize, "Mostrar na barra");
    AppendMenuW(menu, MF_SEPARATOR, 0, null());

    add(menu, MF_STRING, CMD_REFRESH, "Atualizar agora");
    add(menu, MF_STRING | checked(settings::alerts_enabled()), CMD_ALERTS, "Avisos de bateria baixa");
    add(menu, MF_STRING | checked(settings::charge_alert_enabled()), CMD_CHARGE_ALERT, "Avisar em 80% carregando");
    add(menu, MF_STRING | checked(settings::brand_colors_enabled()), CMD_BRANDS, "Cores das marcas");
    add(menu, MF_STRING | checked(settings::idle_pause_enabled()), CMD_IDLE_PAUSE, "Pausar com o PC ocioso");
    add(menu, MF_STRING | checked(settings::autostart_enabled()), CMD_AUTOSTART, "Iniciar com o Windows");
    add(menu, MF_STRING, CMD_CLEAR_HISTORY, "Limpar histórico de bateria");
    let busy = UPDATING.load(std::sync::atomic::Ordering::Relaxed);
    add(menu, MF_STRING | if busy { MF_GRAYED } else { 0 }, CMD_UPDATE, &format!("Procurar atualizações (v{})", update::CURRENT));
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    add(menu, MF_STRING, CMD_EXIT, "Sair");

    let mut pt: POINT = zeroed();
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_RIGHTALIGN, pt.x, pt.y, 0, hwnd, null());
    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(menu); // destroi o submenu junto
    drop(labels);

    match cmd as usize {
        0 => {}
        CMD_REFRESH => wake(),
        CMD_AUTOSTART => settings::set_autostart(!settings::autostart_enabled()),
        CMD_ALERTS => settings::set_alerts(!settings::alerts_enabled()),
        CMD_CHARGE_ALERT => settings::set_charge_alert(!settings::charge_alert_enabled()),
        CMD_CLEAR_HISTORY => {
            let ask = "Apagar o histórico de bateria de todos os dispositivos?";
            if message(ask, MB_YESNO | MB_ICONQUESTION) == IDYES {
                if let Some(h) = HISTORY.lock().unwrap().as_mut() {
                    h.clear();
                    h.save();
                }
                redraw();
            }
        }
        CMD_IDLE_PAUSE => {
            settings::set_idle_pause(!settings::idle_pause_enabled());
            wake();
        }
        CMD_BRANDS => {
            settings::set_brand_colors(!settings::brand_colors_enabled());
            redraw();
        }
        CMD_UPDATE => {
            if !UPDATING.swap(true, std::sync::atomic::Ordering::Relaxed) {
                let controller = hwnd as usize;
                std::thread::spawn(move || {
                    run_update(controller);
                    UPDATING.store(false, std::sync::atomic::Ordering::Relaxed);
                });
            }
        }
        CMD_SHOW_ALL => {
            settings::set_display(&Display::All);
            redraw();
        }
        CMD_EXIT => quit(hwnd),
        c if c >= CMD_ONLY_BASE => {
            if let Some(r) = devices.get(c - CMD_ONLY_BASE) {
                settings::set_display(&Display::Only(r.id.clone()));
                redraw();
            }
        }
        c if c >= CMD_TOGGLE_BASE => {
            if let Some(r) = devices.get(c - CMD_TOGGLE_BASE) {
                settings::toggle_hidden(&r.id);
                redraw();
            }
        }
        _ => {}
    }
}

/// Entradas do cartao: o que esta na barra, com historico e estimativa.
pub(crate) fn card_entries(shown: &[Reading], history: Option<&History>, light: bool) -> Vec<card::Entry> {
    let brands = settings::brand_colors_enabled();
    shown
        .iter()
        .filter(|r| r.status != Status::NotConnected)
        .map(|r| card::Entry {
            name: r.name.clone(),
            status: r.status,
            accent: accent(r, brands, light),
            samples: history.map(|h| h.samples(&r.id)).unwrap_or_default(),
            estimate: history.and_then(|h| h.estimate(&r.id)),
        })
        .collect()
}

unsafe fn show_card() {
    let (widget, light) = with(|a| (a.widget, a.light));
    if widget.is_null() || IsWindow(widget) == 0 {
        return;
    }
    let entries = {
        let h = HISTORY.lock().unwrap();
        card_entries(&shown(readings()), h.as_ref(), light)
    };
    let mut rect: RECT = zeroed();
    GetWindowRect(widget, &mut rect);
    card::toggle(rect, &entries, GetDpiForWindow(widget).max(96), light);
}

unsafe fn quit(controller: HWND) {
    card::close();
    let widget = with(|a| a.widget);
    if !widget.is_null() {
        DestroyWindow(widget);
    }
    DestroyWindow(controller);
}

static UPDATING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn message(text: &str, flags: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let (t, c) = (wide(text), wide("Wireless Battery"));
    unsafe { MessageBoxW(null_mut(), t.as_ptr(), c.as_ptr(), flags | MB_SETFOREGROUND | MB_TOPMOST) }
}

/// Roda fora da thread da interface: a consulta e o download podem levar alguns segundos.
fn run_update(controller: usize) {
    let rel = match update::check() {
        Err(e) => {
            message(&format!("Não foi possível procurar atualizações: {e}."), MB_ICONWARNING);
            return;
        }
        Ok(None) => {
            message(&format!("Você já está na versão mais recente (v{}).", update::CURRENT), MB_ICONINFORMATION);
            return;
        }
        Ok(Some(rel)) => rel,
    };
    let ask = format!("A versão v{} está disponível (você tem a v{}).\n\nBaixar e instalar agora? O app reinicia sozinho.", rel.version, update::CURRENT);
    if message(&ask, MB_YESNO | MB_ICONQUESTION) != IDYES {
        return;
    }
    match update::install(&rel) {
        Ok(exe) if update::restart(&exe) => unsafe {
            PostMessageW(controller as HWND, WM_APP_QUIT, 0, 0);
        },
        Ok(_) => {
            message(&format!("A v{} foi instalada. Abra o Wireless Battery de novo para usá-la.", rel.version), MB_ICONINFORMATION);
            unsafe { PostMessageW(controller as HWND, WM_APP_QUIT, 0, 0) };
        }
        Err(e) => {
            message(&format!("A atualização falhou: {e}.\n\nA versão atual continua instalada."), MB_ICONWARNING);
        }
    }
}

unsafe extern "system" fn controller_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let taskbar_created = with(|a| a.taskbar_created);
    match msg {
        WM_APP_UPDATE => redraw(),
        WM_TIMER => {
            ensure_widget();
            place();
        }
        WM_SETTINGCHANGE => {
            with(|a| a.light = settings::light_theme());
            redraw();
        }
        WM_DEVICECHANGE => {
            wake();
            return 1;
        }
        WM_POWERBROADCAST => {
            if wp == PBT_APMRESUMEAUTOMATIC {
                wake(); // PC voltou da suspensao: os dispositivos podem ter mudado
            }
            return 1;
        }
        WM_APP_MENU => {
            card::close();
            show_menu(hwnd);
        }
        WM_APP_CARD => show_card(),
        WM_APP_QUIT => quit(hwnd),
        WM_DESTROY => PostQuitMessage(0),
        m if m == taskbar_created && m != 0 => {
            // Explorer reiniciou: o widget antigo morreu com a barra antiga.
            with(|a| a.widget = null_mut());
            ensure_widget();
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}

unsafe extern "system" fn widget_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        // Clique esquerdo abre o cartao com o historico; o direito, o menu.
        WM_LBUTTONUP | WM_RBUTTONUP => {
            let controller = with(|a| a.controller);
            PostMessageW(controller, if msg == WM_LBUTTONUP { WM_APP_CARD } else { WM_APP_MENU }, 0, 0);
            0
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
