use std::io;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HMODULE, HWND, LPARAM, LRESULT, POINT, WPARAM};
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
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetWindowDisplayAffinity,
    PeekMessageW, RegisterClassW, SetLayeredWindowAttributes, SetWindowDisplayAffinity,
    SetWindowPos, ShowWindow, TranslateMessage, WindowFromPoint, CS_HREDRAW, CS_VREDRAW,
    HTTRANSPARENT, HWND_TOPMOST, LWA_ALPHA, MSG, PM_REMOVE, SWP_NOACTIVATE, SW_SHOWNOACTIVATE,
    WDA_EXCLUDEFROMCAPTURE, WM_DESTROY, WM_ERASEBKGND, WM_NCHITTEST, WM_PAINT, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::{enumerate_displays, DisplayInfo};

const COMMAND_TIMEOUT: Duration = Duration::from_secs(2);
const LOOP_INTERVAL: Duration = Duration::from_millis(50);
const TOPOLOGY_REFRESH_INTERVAL: Duration = Duration::from_secs(1);
pub(crate) const CONTROL_OVERLAY_CLASS_NAME: &str = "ADHControlIndicatorOverlay";
const CLASS_NAME: PCWSTR = w!("ADHControlIndicatorOverlay");
const INDICATOR_TEXT: &str = "ADH is using your computer";

enum Command {
    Show(Sender<io::Result<()>>),
    Hide(Sender<io::Result<()>>),
    Shutdown,
}

/// Trusted, click-through Windows overlay used to disclose active desktop control.
pub struct ControlOverlay {
    commands: Sender<Command>,
    worker: Option<JoinHandle<()>>,
}

impl ControlOverlay {
    pub fn new() -> io::Result<Self> {
        let (commands, receiver) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("adh-control-overlay".into())
            .spawn(move || overlay_thread(receiver, ready_tx))?;
        match ready_rx.recv_timeout(COMMAND_TIMEOUT) {
            Ok(Ok(())) => Ok(Self {
                commands,
                worker: Some(worker),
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
        self.request(Command::Show)
    }

    pub fn hide(&self) -> io::Result<()> {
        self.request(Command::Hide)
    }

    fn request(&self, command: fn(Sender<io::Result<()>>) -> Command) -> io::Result<()> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.commands
            .send(command(reply_tx))
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "control overlay stopped"))?;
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

fn overlay_thread(receiver: Receiver<Command>, ready: Sender<io::Result<()>>) {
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
    let _ = ready.send(Ok(()));

    let mut windows = Vec::new();
    let mut visible = false;
    let mut topology_generation = String::new();
    let mut last_topology_check = Instant::now();
    loop {
        match receiver.recv_timeout(LOOP_INTERVAL) {
            Ok(Command::Show(reply)) => {
                let result = if visible {
                    Ok(())
                } else {
                    create_overlays(module.into(), &mut windows).map(|generation| {
                        topology_generation = generation;
                        visible = true;
                        last_topology_check = Instant::now();
                    })
                };
                let _ = reply.send(result);
            }
            Ok(Command::Hide(reply)) => {
                destroy_overlays(&mut windows);
                visible = false;
                topology_generation.clear();
                let _ = reply.send(Ok(()));
            }
            Ok(Command::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        pump_messages();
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

        draw_overlay_surface(&surface, hwnd, width, height)?;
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
) -> io::Result<()> {
    let mut update_offset = POINT::default();
    let dxgi_surface: IDXGISurface = surface
        .BeginDraw(None, &mut update_offset)
        .map_err(windows_error)?;
    let draw_result = draw_direct2d(&dxgi_surface, hwnd, width as f32, height as f32);
    let end_result = surface.EndDraw().map_err(windows_error);
    draw_result.and(end_result)
}

unsafe fn draw_direct2d(
    surface: &IDXGISurface,
    hwnd: HWND,
    width: f32,
    height: f32,
) -> io::Result<()> {
    let context = D2D1CreateDeviceContext(surface, None).map_err(windows_error)?;
    context.SetDpi(96.0, 96.0);
    context.BeginDraw();
    context.Clear(Some(&color(0.0, 0.0, 0.0, 0.0)));

    let dpi = GetDpiForWindow(hwnd).max(96) as f32;
    let scale = dpi / 96.0;
    let glow_layers = [
        (11.0, 18.0, 0.025),
        (8.0, 13.0, 0.045),
        (5.5, 8.0, 0.075),
        (3.5, 5.0, 0.13),
        (2.0, 2.8, 0.28),
    ];
    for (inset, stroke, alpha) in glow_layers {
        let brush = context
            .CreateSolidColorBrush(&color(0.12, 0.53, 1.0, alpha), None)
            .map_err(windows_error)?;
        let rect = frame_rect(width, height, inset * scale);
        context.DrawRectangle(&rect, &brush, stroke * scale, None);
    }
    let edge_brush = context
        .CreateSolidColorBrush(&color(0.35, 0.72, 1.0, 0.95), None)
        .map_err(windows_error)?;
    let edge_rect = frame_rect(width, height, 0.75 * scale);
    context.DrawRectangle(&edge_rect, &edge_brush, 1.5 * scale, None);

    let badge_width = (270.0 * scale).min((width - 32.0 * scale).max(1.0));
    let badge_height = 32.0 * scale;
    let badge_left = ((width - badge_width) / 2.0).max(16.0 * scale);
    let badge_top = 10.0 * scale;
    let badge_rect = D2D_RECT_F {
        left: badge_left,
        top: badge_top,
        right: badge_left + badge_width,
        bottom: badge_top + badge_height,
    };
    let badge_shadow_rect = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            top: badge_rect.top + 2.0 * scale,
            bottom: badge_rect.bottom + 2.0 * scale,
            ..badge_rect
        },
        radiusX: 9.0 * scale,
        radiusY: 9.0 * scale,
    };
    let badge_rounded = D2D1_ROUNDED_RECT {
        rect: badge_rect,
        radiusX: 9.0 * scale,
        radiusY: 9.0 * scale,
    };
    let shadow_brush = context
        .CreateSolidColorBrush(&color(0.0, 0.08, 0.22, 0.24), None)
        .map_err(windows_error)?;
    let badge_brush = context
        .CreateSolidColorBrush(&color(0.04, 0.34, 0.76, 0.92), None)
        .map_err(windows_error)?;
    let badge_outline = context
        .CreateSolidColorBrush(&color(0.45, 0.78, 1.0, 0.42), None)
        .map_err(windows_error)?;
    context.FillRoundedRectangle(&badge_shadow_rect, &shadow_brush);
    context.FillRoundedRectangle(&badge_rounded, &badge_brush);
    context.DrawRoundedRectangle(&badge_rounded, &badge_outline, 1.0 * scale, None);

    let write_factory: IDWriteFactory =
        DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).map_err(windows_error)?;
    let text_format = write_factory
        .CreateTextFormat(
            w!("Segoe UI"),
            None,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            13.0 * scale,
            w!("en-US"),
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
    let text = INDICATOR_TEXT.encode_utf16().collect::<Vec<_>>();
    context.DrawText(
        &text,
        &text_format,
        &badge_rect,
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
    use super::{color, frame_rect};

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
