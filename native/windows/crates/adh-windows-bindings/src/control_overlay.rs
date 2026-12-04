use std::cell::Cell;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HMODULE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateDeviceContext, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice3, IDCompositionDesktopDevice, IDCompositionSurface,
    IDCompositionTarget, IDCompositionVisual2,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM,
};
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGISurface};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows::Win32::System::Com::{
    CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetWindowDisplayAffinity, MsgWaitForMultipleObjectsEx, PeekMessageW, PostThreadMessageW, RegisterClassW, SetLayeredWindowAttributes,
    SetWindowDisplayAffinity, SetWindowPos, SetWindowsHookExW, ShowWindow, TranslateMessage,
    UnhookWindowsHookEx, WindowFromPoint, CS_HREDRAW, CS_VREDRAW, HHOOK, HTTRANSPARENT,
    HWND_TOPMOST, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LWA_ALPHA, MA_NOACTIVATE, MSG, PM_REMOVE,
    MWMO_INPUTAVAILABLE, QS_ALLINPUT, SWP_NOACTIVATE, SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE, WH_KEYBOARD_LL, WM_APP, WM_CLOSE,
    WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_MOUSEACTIVATE, WM_NCHITTEST, WM_PAINT, WM_SYSKEYDOWN,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    WS_POPUP,
};

use crate::{enumerate_displays, DisplayInfo};

const COMMAND_TIMEOUT: Duration = Duration::from_secs(2);
const COMMAND_READY: u32 = WM_APP + 1;
const TOPOLOGY_REFRESH_INTERVAL: Duration = Duration::from_secs(1);
pub(crate) const CONTROL_OVERLAY_CLASS_NAME: &str = "ADHControlIndicatorOverlay";
const CLASS_NAME: PCWSTR = w!("ADHControlIndicatorOverlay");
thread_local! { static STOP_REQUESTED: Cell<bool> = const { Cell::new(false) }; }

#[derive(Clone, Copy)]
struct OverlayText {
    indicator: &'static str,
    stop: &'static str,
    locale: &'static str,
}

fn overlay_text(language: u16) -> OverlayText {
    let (indicator, stop, locale) = match language & 0x03ff {
        0x04 if matches!(language, 0x0404 | 0x0c04 | 0x1404) => {
            ("ADH 正在使用你的電腦", "按 Esc 停止", "zh-TW")
        }
        0x04 => ("ADH 正在使用你的电脑", "按 Esc 停止", "zh-CN"),
        0x11 => ("ADH がコンピューターを操作中", "Esc で停止", "ja-JP"),
        0x12 => ("ADH가 컴퓨터를 사용 중입니다", "Esc 키로 중지", "ko-KR"),
        0x07 => ("ADH steuert Ihren Computer", "Esc zum Stoppen", "de-DE"),
        0x0c => (
            "ADH utilise votre ordinateur",
            "Échap pour arrêter",
            "fr-FR",
        ),
        0x0a => ("ADH está usando tu equipo", "Esc para detener", "es-ES"),
        0x10 => ("ADH sta usando il computer", "Esc per fermare", "it-IT"),
        0x16 => ("ADH está usando seu computador", "Esc para parar", "pt-BR"),
        0x19 => ("ADH управляет компьютером", "Esc — остановить", "ru-RU"),
        _ => ("ADH is using your computer", "Esc to stop", "en-US"),
    };
    OverlayText {
        indicator,
        stop,
        locale,
    }
}

enum Command {
    Show(Sender<io::Result<()>>),
    Hide(Sender<io::Result<()>>),
    Shutdown,
}

/// Trusted, click-through Windows overlay used to disclose active desktop control.
pub struct ControlOverlay {
    commands: Sender<Command>,
    thread_id: u32,
    worker: Option<JoinHandle<()>>,
    stop_requested: Arc<AtomicBool>,
}

impl ControlOverlay {
    pub fn new() -> io::Result<Self> {
        let (commands, receiver) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel();
        let stop_requested = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop_requested);
        let worker = thread::Builder::new()
            .name("adh-control-overlay".into())
            .spawn(move || overlay_thread(receiver, ready_tx, worker_stop))?;
        match ready_rx.recv_timeout(COMMAND_TIMEOUT) {
            Ok(Ok(thread_id)) => Ok(Self {
                thread_id,
                commands,
                worker: Some(worker),
                stop_requested,
            }),
            Ok(Err(error)) => {
                let _ = worker.join();
                Err(error)
            }
            Err(error) => Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("control overlay initialization timed out: {error}"),
            )),
        }
    }

    pub fn show(&self) -> io::Result<()> {
        if self.stop_requested() {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "desktop control stopped by user",
            ));
        }
        self.request(Command::Show)
    }

    pub fn stop_requested(&self) -> bool {
        self.stop_requested.load(Ordering::Acquire)
    }

    pub fn hide(&self) -> io::Result<()> {
        self.request(Command::Hide)
    }

    fn wake_worker(&self) {
        // The queue exists before initialization returns. A full OS queue already
        // wakes the message wait; the channel remains the source of commands.
        let _ = unsafe { PostThreadMessageW(self.thread_id, COMMAND_READY, WPARAM(0), LPARAM(0)) };
    }

    fn request(&self, command: fn(Sender<io::Result<()>>) -> Command) -> io::Result<()> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.commands
            .send(command(reply_tx))
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "control overlay stopped"))?;
        self.wake_worker();
        reply_rx.recv_timeout(COMMAND_TIMEOUT).map_err(|error| {
            io::Error::new(
                io::ErrorKind::TimedOut,
                format!("control overlay command timed out: {error}"),
            )
        })?
    }
}

impl Drop for ControlOverlay {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Shutdown);
        self.wake_worker();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct ComApartment;

impl ComApartment {
    fn initialize() -> io::Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)
                .ok()
                .map_err(windows_error)?;
        }
        Ok(Self)
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

struct OverlayWindow {
    hwnd: HWND,
    _d3d_device: ID3D11Device,
    _composition_device: IDCompositionDesktopDevice,
    _target: IDCompositionTarget,
    _root_visual: IDCompositionVisual2,
    _surface: IDCompositionSurface,
}

struct EscapeHook(HHOOK);

impl EscapeHook {
    fn install() -> io::Result<Self> {
        unsafe {
            let module = GetModuleHandleW(None).map_err(windows_error)?;
            SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), module, 0)
                .map(Self)
                .map_err(windows_error)
        }
    }
}

impl Drop for EscapeHook {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWindowsHookEx(self.0) };
    }
}

fn is_user_escape(message: usize, key: &KBDLLHOOKSTRUCT) -> bool {
    matches!(message as u32, WM_KEYDOWN | WM_SYSKEYDOWN)
        && key.vkCode == 0x1b
        && key.flags.0 & LLKHF_INJECTED.0 == 0
}

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && is_user_escape(wparam.0, &*(lparam.0 as *const KBDLLHOOKSTRUCT)) {
        STOP_REQUESTED.with(|stop| stop.set(true));
        return LRESULT(1);
    }
    CallNextHookEx(None, code, wparam, lparam)
}

fn overlay_thread(
    receiver: Receiver<Command>,
    ready: Sender<io::Result<u32>>,
    stop_requested: Arc<AtomicBool>,
) {
    let _apartment = match ComApartment::initialize() {
        Ok(apartment) => apartment,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    let module = match unsafe { GetModuleHandleW(None) } {
        Ok(module) => module,
        Err(error) => {
            let _ = ready.send(Err(windows_error(error)));
            return;
        }
    };
    let class = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(window_proc),
        hInstance: module.into(),
        lpszClassName: CLASS_NAME,
        ..Default::default()
    };
    if unsafe { RegisterClassW(&class) } == 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(1410) {
            let _ = ready.send(Err(error));
            return;
        }
    }
    pump_messages(); // Create the Win32 queue before publishing the thread ID.
    let _ = ready.send(Ok(unsafe { GetCurrentThreadId() }));

    let mut windows = Vec::new();
    let mut visible = false;
    let mut escape_hook = None;
    let mut topology_generation = String::new();
    let mut last_topology_check = Instant::now();
    loop {
        match receiver.try_recv() {
            Ok(Command::Show(reply)) => {
                let result = if stop_requested.load(Ordering::Acquire) {
                    Err(io::Error::new(
                        io::ErrorKind::Interrupted,
                        "desktop control stopped by user",
                    ))
                } else if visible {
                    Ok(())
                } else {
                    EscapeHook::install().and_then(|hook| {
                        create_overlays(module.into(), &mut windows).map(|generation| {
                            escape_hook = Some(hook);
                            topology_generation = generation;
                            visible = true;
                            last_topology_check = Instant::now();
                        })
                    })
                };
                let _ = reply.send(result);
            }
            Ok(Command::Hide(reply)) => {
                escape_hook = None;
                destroy_overlays(&mut windows);
                visible = false;
                topology_generation.clear();
                let _ = reply.send(Ok(()));
            }
            Ok(Command::Shutdown) | Err(TryRecvError::Disconnected) => break,
            Err(TryRecvError::Empty) => {
                // Low-level hooks run via sent messages on this thread. Waiting
                // only on the command channel stalls every injected keystroke.
                unsafe {
                    MsgWaitForMultipleObjectsEx(None, TOPOLOGY_REFRESH_INTERVAL.as_millis() as u32,
                                                QS_ALLINPUT, MWMO_INPUTAVAILABLE);
                }
            }
        }
        pump_messages();
        if STOP_REQUESTED.with(|clicked| clicked.replace(false)) {
            escape_hook = None;
            stop_requested.store(true, Ordering::Release);
            destroy_overlays(&mut windows);
            visible = false;
        }
        if visible && last_topology_check.elapsed() >= TOPOLOGY_REFRESH_INTERVAL {
            last_topology_check = Instant::now();
            if let Ok(displays) = enumerate_displays() {
                let generation = displays
                    .first()
                    .map(|display| display.topology_generation.clone())
                    .unwrap_or_default();
                if generation != topology_generation {
                    let mut replacements = Vec::new();
                    if create_overlays_for(module.into(), &displays, &mut replacements).is_ok() {
                        destroy_overlays(&mut windows);
                        windows = replacements;
                        topology_generation = generation;
                    } else {
                        destroy_overlays(&mut replacements);
                    }
                }
            }
        }
    }
    drop(escape_hook);
    destroy_overlays(&mut windows);
}

fn create_overlays(
    instance: windows::Win32::Foundation::HINSTANCE,
    windows: &mut Vec<OverlayWindow>,
) -> io::Result<String> {
    let displays = enumerate_displays()?;
    if displays.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "no interactive displays are available for the control indicator",
        ));
    }
    let generation = displays
        .first()
        .map(|display| display.topology_generation.clone())
        .unwrap_or_default();
    create_overlays_for(instance, &displays, windows)?;
    Ok(generation)
}

fn create_overlays_for(
    instance: windows::Win32::Foundation::HINSTANCE,
    displays: &[DisplayInfo],
    windows: &mut Vec<OverlayWindow>,
) -> io::Result<()> {
    for display in displays {
        match create_overlay_window(instance, display) {
            Ok(window) => windows.push(window),
            Err(error) => {
                destroy_overlays(windows);
                return Err(error);
            }
        }
    }
    Ok(())
}

fn create_overlay_window(
    instance: windows::Win32::Foundation::HINSTANCE,
    display: &DisplayInfo,
) -> io::Result<OverlayWindow> {
    let bounds = display.bounds;
    let width = bounds.right.saturating_sub(bounds.left);
    let height = bounds.bottom.saturating_sub(bounds.top);
    let surface_width = u32::try_from(width).map_err(io::Error::other)?;
    let surface_height = u32::try_from(height).map_err(io::Error::other)?;
    if surface_width == 0 || surface_height == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "control overlay display bounds are empty",
        ));
    }
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED,
            CLASS_NAME,
            w!("ADH computer control indicator"),
            WS_POPUP,
            bounds.left,
            bounds.top,
            width,
            height,
            None,
            None,
            instance,
            None,
        )
        .map_err(windows_error)?
    };
    let result =
        configure_overlay_window(hwnd, surface_width, surface_height, bounds.left, bounds.top);
    match result {
        Ok(window) => Ok(window),
        Err(error) => {
            let _ = unsafe { DestroyWindow(hwnd) };
            Err(error)
        }
    }
}

fn configure_overlay_window(
    hwnd: HWND,
    width: u32,
    height: u32,
    left: i32,
    top: i32,
) -> io::Result<OverlayWindow> {
    unsafe {
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            left,
            top,
            i32::try_from(width).map_err(io::Error::other)?,
            i32::try_from(height).map_err(io::Error::other)?,
            SWP_NOACTIVATE,
        )
        .map_err(windows_error)?;

        // For a top-level window WS_EX_TRANSPARENT only provides reliable
        // cross-process mouse pass-through when paired with WS_EX_LAYERED.
        SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)
            .map_err(windows_error)
            .map_err(|error| overlay_stage_error("configure layered input pass-through", error))?;

        SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).map_err(windows_error)?;
        let mut affinity = 0;
        GetWindowDisplayAffinity(hwnd, &mut affinity).map_err(windows_error)?;
        if affinity != WDA_EXCLUDEFROMCAPTURE.0 {
            return Err(io::Error::other(format!(
                "control overlay capture exclusion verification failed: expected {}, got {affinity}",
                WDA_EXCLUDEFROMCAPTURE.0
            )));
        }

        let d3d_device = create_d3d_device()
            .map_err(|error| overlay_stage_error("create D3D11 device", error))?;
        let dxgi_device: IDXGIDevice = d3d_device
            .cast()
            .map_err(windows_error)
            .map_err(|error| overlay_stage_error("query IDXGIDevice", error))?;
        // DCompositionCreateDevice3 only accepts IDCompositionDevice or
        // IDCompositionDesktopDevice as its requested interface. Request the
        // desktop interface directly because it owns CreateTargetForHwnd.
        let composition_device: IDCompositionDesktopDevice =
            DCompositionCreateDevice3(&dxgi_device)
                .map_err(windows_error)
                .map_err(|error| {
                    overlay_stage_error("create DirectComposition desktop device", error)
                })?;
        let target = composition_device
            .CreateTargetForHwnd(hwnd, true)
            .map_err(windows_error)
            .map_err(|error| overlay_stage_error("create composition target", error))?;
        let root_visual = composition_device
            .CreateVisual()
            .map_err(windows_error)
            .map_err(|error| overlay_stage_error("create composition visual", error))?;
        let surface = composition_device
            .CreateSurface(
                width,
                height,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_ALPHA_MODE_PREMULTIPLIED,
            )
            .map_err(windows_error)
            .map_err(|error| overlay_stage_error("create composition surface", error))?;

        draw_overlay_surface(&surface, hwnd, width, height, false)?;
        let glow_surface = composition_device
            .CreateSurface(
                width,
                height,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_ALPHA_MODE_PREMULTIPLIED,
            )
            .map_err(windows_error)?;
        draw_overlay_surface(&glow_surface, hwnd, width, height, true)?;
        let glow_visual = composition_device.CreateVisual().map_err(windows_error)?;
        glow_visual
            .SetContent(&glow_surface)
            .map_err(windows_error)?;
        let breathing = composition_device
            .CreateAnimation()
            .map_err(windows_error)?;
        breathing
            .AddSinusoidal(0.0, 0.72, 0.28, 0.22, 0.0)
            .map_err(windows_error)?;
        let effect = composition_device
            .CreateEffectGroup()
            .map_err(windows_error)?;
        effect.SetOpacity(&breathing).map_err(windows_error)?;
        glow_visual.SetEffect(&effect).map_err(windows_error)?;
        root_visual
            .AddVisual(&glow_visual, false, None)
            .map_err(windows_error)?;
        root_visual.SetContent(&surface).map_err(windows_error)?;
        target.SetRoot(&root_visual).map_err(windows_error)?;
        composition_device.Commit().map_err(windows_error)?;
        composition_device
            .WaitForCommitCompletion()
            .map_err(windows_error)?;
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        verify_input_passthrough(hwnd, left, top, width, height)?;

        Ok(OverlayWindow {
            hwnd,
            _d3d_device: d3d_device,
            _composition_device: composition_device,
            _target: target,
            _root_visual: root_visual,
            _surface: surface,
        })
    }
}

fn badge_rect(width: f32, scale: f32) -> D2D_RECT_F {
    let badge_width = (440.0 * scale).min((width - 32.0 * scale).max(1.0));
    let left = ((width - badge_width) / 2.0).max(0.0);
    D2D_RECT_F {
        left,
        top: 16.0 * scale,
        right: left + badge_width,
        bottom: 54.0 * scale,
    }
}

unsafe fn verify_input_passthrough(
    hwnd: HWND,
    left: i32,
    top: i32,
    width: u32,
    height: u32,
) -> io::Result<()> {
    let width = i32::try_from(width).map_err(io::Error::other)?;
    let height = i32::try_from(height).map_err(io::Error::other)?;
    let right_inset = width.saturating_sub(2);
    let bottom_inset = height.saturating_sub(2);
    let probes = [
        POINT {
            x: left.saturating_add(width / 2),
            y: top.saturating_add(1),
        },
        POINT {
            x: left.saturating_add(width / 2),
            y: top.saturating_add(24.min(bottom_inset)),
        },
        POINT {
            x: left.saturating_add(1),
            y: top.saturating_add(height / 2),
        },
        POINT {
            x: left.saturating_add(right_inset),
            y: top.saturating_add(height / 2),
        },
    ];
    if probes
        .into_iter()
        .any(|point| WindowFromPoint(point) == hwnd)
    {
        return Err(io::Error::other(
            "control overlay input pass-through verification failed",
        ));
    }
    Ok(())
}

unsafe fn create_d3d_device() -> io::Result<ID3D11Device> {
    let mut device = None;
    D3D11CreateDevice(
        None,
        D3D_DRIVER_TYPE_HARDWARE,
        HMODULE::default(),
        D3D11_CREATE_DEVICE_BGRA_SUPPORT,
        None,
        D3D11_SDK_VERSION,
        Some(&mut device),
        None,
        None,
    )
    .map_err(windows_error)?;
    device.ok_or_else(|| io::Error::other("D3D11CreateDevice returned no overlay device"))
}

unsafe fn draw_overlay_surface(
    surface: &IDCompositionSurface,
    hwnd: HWND,
    width: u32,
    height: u32,
    glow_only: bool,
) -> io::Result<()> {
    let mut update_offset = POINT::default();
    let dxgi_surface: IDXGISurface = surface
        .BeginDraw(None, &mut update_offset)
        .map_err(windows_error)?;
    let draw_result = draw_direct2d(&dxgi_surface, hwnd, width as f32, height as f32, glow_only);
    let end_result = surface.EndDraw().map_err(windows_error);
    draw_result.and(end_result)
}

unsafe fn draw_direct2d(
    surface: &IDXGISurface,
    hwnd: HWND,
    width: f32,
    height: f32,
    glow_only: bool,
) -> io::Result<()> {
    let context = D2D1CreateDeviceContext(surface, None).map_err(windows_error)?;
    context.SetDpi(96.0, 96.0);
    context.BeginDraw();
    context.Clear(Some(&color(0.0, 0.0, 0.0, 0.0)));

    let dpi = GetDpiForWindow(hwnd).max(96) as f32;
    let scale = dpi / 96.0;
    let badge_rect = badge_rect(width, scale);
    let badge_rounded = D2D1_ROUNDED_RECT {
        rect: badge_rect,
        radiusX: 11.0 * scale,
        radiusY: 11.0 * scale,
    };
    if glow_only {
        // Broad cyan glow rolls gently into a crisp blue rim. Drawing once and
        // animating opacity in DirectComposition leaves Python/UIA threads free.
        for (inset, stroke, alpha) in [
            (21.0, 40.0, 0.015),
            (14.0, 27.0, 0.025),
            (9.0, 17.0, 0.045),
            (5.0, 9.0, 0.10),
            (2.5, 4.0, 0.24),
        ] {
            let brush = context
                .CreateSolidColorBrush(&color(0.10, 0.63, 1.0, alpha), None)
                .map_err(windows_error)?;
            context.DrawRectangle(
                &frame_rect(width, height, inset * scale),
                &brush,
                stroke * scale,
                None,
            );
        }
        for (spread, alpha) in [(12.0, 0.025), (8.0, 0.05), (4.0, 0.10)] {
            let brush = context
                .CreateSolidColorBrush(&color(0.08, 0.65, 1.0, alpha), None)
                .map_err(windows_error)?;
            context.DrawRoundedRectangle(&badge_rounded, &brush, spread * scale, None);
        }
        return context.EndDraw(None, None).map_err(windows_error);
    }
    let edge = context
        .CreateSolidColorBrush(&color(0.36, 0.78, 1.0, 0.85), None)
        .map_err(windows_error)?;
    context.DrawRectangle(
        &frame_rect(width, height, 0.75 * scale),
        &edge,
        1.5 * scale,
        None,
    );
    let badge_brush = context
        .CreateSolidColorBrush(&color(0.035, 0.22, 0.43, 0.94), None)
        .map_err(windows_error)?;
    let outline = context
        .CreateSolidColorBrush(&color(0.40, 0.78, 1.0, 0.55), None)
        .map_err(windows_error)?;
    context.FillRoundedRectangle(&badge_rounded, &badge_brush);
    context.DrawRoundedRectangle(&badge_rounded, &outline, 1.0 * scale, None);

    let write_factory: IDWriteFactory =
        DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).map_err(windows_error)?;
    let labels = overlay_text(GetUserDefaultUILanguage());
    let locale: Vec<u16> = labels.locale.encode_utf16().chain(Some(0)).collect();
    let text_format = write_factory
        .CreateTextFormat(
            w!("Segoe UI"),
            None,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            13.0 * scale,
            PCWSTR(locale.as_ptr()),
        )
        .map_err(windows_error)?;
    text_format
        .SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)
        .map_err(windows_error)?;
    text_format
        .SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)
        .map_err(windows_error)?;
    text_format
        .SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)
        .map_err(windows_error)?;
    let text_brush = context
        .CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 0.97), None)
        .map_err(windows_error)?;
    let text = format!("{}   ·   {}", labels.indicator, labels.stop)
        .encode_utf16()
        .collect::<Vec<_>>();
    let text_rect = D2D_RECT_F {
        left: badge_rect.left + 12.0 * scale,
        right: badge_rect.right - 12.0 * scale,
        ..badge_rect
    };
    context.DrawText(
        &text,
        &text_format,
        &text_rect,
        &text_brush,
        D2D1_DRAW_TEXT_OPTIONS_NONE,
        DWRITE_MEASURING_MODE_NATURAL,
    );

    context.EndDraw(None, None).map_err(windows_error)
}

fn frame_rect(width: f32, height: f32, inset: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: inset,
        top: inset,
        right: (width - inset).max(inset),
        bottom: (height - inset).max(inset),
    }
}

const fn color(red: f32, green: f32, blue: f32, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: red,
        g: green,
        b: blue,
        a: alpha,
    }
}

fn destroy_overlays(windows: &mut Vec<OverlayWindow>) {
    for window in windows.drain(..) {
        let _ = unsafe { DestroyWindow(window.hwnd) };
    }
}

fn pump_messages() {
    let mut message = MSG::default();
    while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_ERASEBKGND => LRESULT(1),
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_CLOSE => {
            STOP_REQUESTED.with(|clicked| clicked.set(true));
            LRESULT(0)
        }
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut paint);
            let _ = EndPaint(hwnd, &paint);
            LRESULT(0)
        }
        WM_DESTROY => LRESULT(0),
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

fn windows_error(error: windows::core::Error) -> io::Error {
    io::Error::other(error.to_string())
}

fn overlay_stage_error(stage: &str, error: io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{stage}: {error}"))
}

#[cfg(test)]
mod tests {
    use super::{badge_rect, color, frame_rect, overlay_text};

    #[test]
    fn display_language_selects_both_labels_and_falls_back_to_english() {
        assert_eq!(overlay_text(0x0804).indicator, "ADH 正在使用你的电脑");
        assert_eq!(overlay_text(0x1004).stop, "按 Esc 停止");
        assert_eq!(overlay_text(0x0404).indicator, "ADH 正在使用你的電腦");
        assert_eq!(overlay_text(0x0c04).locale, "zh-TW");
        assert_eq!(overlay_text(0x0411).stop, "Esc で停止");
        assert_eq!(overlay_text(0x0c0c).stop, "Échap pour arrêter");
        assert_eq!(overlay_text(0x0809).stop, "Esc to stop");
        assert_eq!(overlay_text(0xffff).indicator, "ADH is using your computer");
    }

    #[test]
    fn badge_geometry_scales_and_stays_on_small_displays() {
        for (width, scale) in [(1920.0, 1.0), (3840.0, 2.0), (640.0, 2.0)] {
            let rect = badge_rect(width, scale);
            assert!(rect.left >= 0.0 && rect.right <= width);
            assert_eq!(rect.bottom - rect.top, 38.0 * scale);
        }
    }

    #[test]
    fn only_physical_escape_keydown_stops_control() {
        use super::*;
        let mut key = KBDLLHOOKSTRUCT {
            vkCode: 0x1b,
            ..Default::default()
        };
        assert!(is_user_escape(WM_KEYDOWN as usize, &key));
        assert!(!is_user_escape(0x101, &key)); // key up
        key.flags = LLKHF_INJECTED;
        assert!(!is_user_escape(WM_KEYDOWN as usize, &key));
        key.flags = Default::default();
        key.vkCode = 0x41;
        assert!(!is_user_escape(WM_KEYDOWN as usize, &key));
    }

    #[test]
    #[ignore = "requires an unlocked interactive Windows desktop; briefly displays the overlay"]
    fn interactive_overlay_remains_click_through_and_can_stop() {
        use super::*;
        use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, IsWindow, PostMessageW};
        let overlay = ControlOverlay::new().unwrap();
        overlay.show().unwrap();
        unsafe {
            let host = FindWindowW(CLASS_NAME, w!("ADH computer control indicator")).unwrap();
            let display = enumerate_displays().unwrap().remove(0);
            verify_input_passthrough(
                host,
                display.bounds.left,
                display.bounds.top,
                (display.bounds.right - display.bounds.left) as u32,
                (display.bounds.bottom - display.bounds.top) as u32,
            )
            .unwrap();
            let mut affinity = 0;
            GetWindowDisplayAffinity(host, &mut affinity).unwrap();
            assert_eq!(affinity, WDA_EXCLUDEFROMCAPTURE.0);
            // Exercise the shared stop path without injecting Escape into the user's app.
            PostMessageW(host, WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
            let deadline = Instant::now() + Duration::from_secs(2);
            while !overlay.stop_requested() || IsWindow(host).as_bool() {
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(20));
            }
            assert!(overlay.show().is_err());
        }
    }

    #[test]
    fn polished_frame_geometry_stays_inside_the_composition_surface() {
        let frame = frame_rect(1920.0, 1080.0, 11.0);
        assert_eq!((frame.left, frame.top), (11.0, 11.0));
        assert_eq!((frame.right, frame.bottom), (1909.0, 1069.0));
    }

    #[test]
    fn direct2d_colors_keep_independent_alpha_for_glow_falloff() {
        let glow = color(0.12, 0.53, 1.0, 0.025);
        let edge = color(0.35, 0.72, 1.0, 0.95);
        assert!(glow.a < edge.a);
        assert_eq!(edge.b, 1.0);
    }
}
