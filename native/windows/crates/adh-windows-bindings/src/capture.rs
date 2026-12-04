use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use miniz_oxide::deflate::compress_to_vec_zlib;
use windows::core::{Interface, HSTRING};
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::Imaging::{BitmapBufferAccessMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Win32::Foundation::{HMODULE, HWND, RECT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    ReleaseDC, SelectObject, BITMAPINFO, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, SRCCOPY,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::WinRT::Direct3D11::CreateDirect3D11DeviceFromDXGIDevice;
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::System::WinRT::{
    IMemoryBufferByteAccess, RoGetActivationFactory, RoInitialize, RoUninitialize,
    RO_INIT_MULTITHREADED,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindow, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId,
    IsHungAppWindow, IsWindowVisible, GWL_STYLE, GW_HWNDPREV, GW_OWNER, PW_RENDERFULLCONTENT,
    WS_CAPTION, WS_POPUP,
};

use crate::{resolve_window, NativeRect};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CaptureResult {
    pub width: u32,
    pub height: u32,
    pub media_type: &'static str,
    pub backend: &'static str,
    pub fallback_reason: Option<String>,
}

pub fn capture_window_to_png(window_id: &str, path: &Path) -> io::Result<CaptureResult> {
    let window = resolve_window(window_id)?;
    let hwnd = HWND(
        window
            .hwnd()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid window id"))?
            as *mut _,
    );
    match capture_with_wgc(hwnd, window.bounds, path) {
        Ok(result) => Ok(result),
        Err(primary) => {
            let result = capture_with_print_window(hwnd, window.bounds, path)?;
            Ok(with_fallback_reason(result, &primary))
        }
    }
}

pub fn capture_display_to_png(bounds: NativeRect, path: &Path) -> io::Result<CaptureResult> {
    let width = bounds.width();
    let height = bounds.height();
    if width == 0 || height == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "display_empty_bounds",
        ));
    }
    let width_i32 = i32::try_from(width).map_err(io::Error::other)?;
    let height_i32 = i32::try_from(height).map_err(io::Error::other)?;
    unsafe {
        let source_dc = GetDC(HWND::default());
        if source_dc.is_invalid() {
            return Err(io::Error::last_os_error());
        }
        let memory_dc = CreateCompatibleDC(source_dc);
        if memory_dc.is_invalid() {
            let _ = ReleaseDC(HWND::default(), source_dc);
            return Err(io::Error::last_os_error());
        }
        let bitmap = CreateCompatibleBitmap(source_dc, width_i32, height_i32);
        if bitmap.is_invalid() {
            let _ = DeleteDC(memory_dc);
            let _ = ReleaseDC(HWND::default(), source_dc);
            return Err(io::Error::last_os_error());
        }
        let previous = SelectObject(memory_dc, bitmap);
        let copied = BitBlt(
            memory_dc,
            0,
            0,
            width_i32,
            height_i32,
            source_dc,
            bounds.left,
            bounds.top,
            SRCCOPY | CAPTUREBLT,
        )
        .is_ok();
        let row_bytes = width as usize * 4;
        let mut pixels = vec![0u8; row_bytes * height as usize];
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = std::mem::size_of_val(&info.bmiHeader) as u32;
        info.bmiHeader.biWidth = width_i32;
        info.bmiHeader.biHeight = -height_i32;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB.0;
        let rows = if copied {
            GetDIBits(
                memory_dc,
                bitmap,
                0,
                height,
                Some(pixels.as_mut_ptr().cast()),
                &mut info,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };
        let _ = SelectObject(memory_dc, previous);
        let _ = DeleteObject(bitmap);
        let _ = DeleteDC(memory_dc);
        let _ = ReleaseDC(HWND::default(), source_dc);
        if !copied || rows == 0 {
            return Err(io::Error::other("display_capture_failed"));
        }
        validate_pixels(&pixels)?;
        write_png(path, width, height, &pixels)?;
    }
    Ok(CaptureResult {
        width,
        height,
        media_type: "image/png",
        backend: "gdi_display",
        fallback_reason: None,
    })
}

fn with_fallback_reason(mut result: CaptureResult, primary: &io::Error) -> CaptureResult {
    result.fallback_reason = Some(primary.to_string());
    result
}

fn capture_with_wgc(hwnd: HWND, bounds: NativeRect, path: &Path) -> io::Result<CaptureResult> {
    let _winrt = WinRtApartment::initialize()?;
    let factory: IGraphicsCaptureItemInterop = unsafe {
        RoGetActivationFactory(&HSTRING::from(
            "Windows.Graphics.Capture.GraphicsCaptureItem",
        ))
        .map_err(windows_error)?
    };
    let item: GraphicsCaptureItem =
        unsafe { factory.CreateForWindow(hwnd).map_err(windows_error)? };
    let size = item.Size().map_err(windows_error)?;
    if size.Width <= 0 || size.Height <= 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "wgc_empty_capture_size",
        ));
    }
    let device = create_direct3d_device()?;
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
        &device,
        DirectXPixelFormat::B8G8R8A8UIntNormalized,
        1,
        size,
    )
    .map_err(windows_error)?;
    let session = pool.CreateCaptureSession(&item).map_err(windows_error)?;
    session.StartCapture().map_err(windows_error)?;
    let frame = next_frame(&pool, Duration::from_secs(2))?;
    let surface = frame.Surface().map_err(windows_error)?;
    let bitmap = SoftwareBitmap::CreateCopyFromSurfaceAsync(&surface)
        .map_err(windows_error)?
        .get()
        .map_err(windows_error)?;
    let bitmap = if bitmap.BitmapPixelFormat().map_err(windows_error)? == BitmapPixelFormat::Bgra8 {
        bitmap
    } else {
        SoftwareBitmap::Convert(&bitmap, BitmapPixelFormat::Bgra8).map_err(windows_error)?
    };
    let (width, height, mut pixels) = bitmap_pixels(&bitmap)?;
    if width == bounds.width() && height == bounds.height() {
        include_owned_popups(hwnd, bounds, &mut pixels);
    }
    validate_pixels(&pixels)?;
    write_png(path, width, height, &pixels)?;
    let _ = session.Close();
    let _ = pool.Close();
    Ok(CaptureResult {
        width,
        height,
        media_type: "image/png",
        backend: "windows_graphics_capture",
        fallback_reason: None,
    })
}

fn create_direct3d_device() -> io::Result<IDirect3DDevice> {
    let mut native: Option<ID3D11Device> = None;
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut native),
            None,
            None,
        )
        .map_err(windows_error)?;
    }
    let native = native.ok_or_else(|| io::Error::other("D3D11CreateDevice returned no device"))?;
    let dxgi: IDXGIDevice = native.cast().map_err(windows_error)?;
    let inspectable =
        unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi).map_err(windows_error)? };
    inspectable.cast().map_err(windows_error)
}

fn next_frame(
    pool: &Direct3D11CaptureFramePool,
    timeout: Duration,
) -> io::Result<windows::Graphics::Capture::Direct3D11CaptureFrame> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Ok(frame) = pool.TryGetNextFrame() {
            return Ok(frame);
        }
        if Instant::now() >= deadline {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "wgc_frame_timeout"));
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn bitmap_pixels(bitmap: &SoftwareBitmap) -> io::Result<(u32, u32, Vec<u8>)> {
    let width = bitmap.PixelWidth().map_err(windows_error)? as u32;
    let height = bitmap.PixelHeight().map_err(windows_error)? as u32;
    let buffer = bitmap
        .LockBuffer(BitmapBufferAccessMode::Read)
        .map_err(windows_error)?;
    let description = buffer.GetPlaneDescription(0).map_err(windows_error)?;
    let reference = buffer.CreateReference().map_err(windows_error)?;
    let access: IMemoryBufferByteAccess = reference.cast().map_err(windows_error)?;
    let mut pointer = std::ptr::null_mut();
    let mut capacity = 0;
    unsafe {
        access
            .GetBuffer(&mut pointer, &mut capacity)
            .map_err(windows_error)?;
    }
    if pointer.is_null() || description.Stride <= 0 || description.StartIndex < 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid WGC bitmap buffer",
        ));
    }
    let row_bytes = width as usize * 4;
    let stride = description.Stride as usize;
    let start = description.StartIndex as usize;
    let required = start
        .saturating_add(stride.saturating_mul(height.saturating_sub(1) as usize))
        .saturating_add(row_bytes);
    if required > capacity as usize {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "WGC bitmap buffer is shorter than its plane description",
        ));
    }
    let source = unsafe { std::slice::from_raw_parts(pointer, capacity as usize) };
    let mut pixels = vec![0u8; row_bytes * height as usize];
    for row in 0..height as usize {
        let source_start = start + row * stride;
        let destination_start = row * row_bytes;
        pixels[destination_start..destination_start + row_bytes]
            .copy_from_slice(&source[source_start..source_start + row_bytes]);
    }
    Ok((width, height, pixels))
}

fn capture_with_print_window(
    hwnd: HWND,
    bounds: NativeRect,
    path: &Path,
) -> io::Result<CaptureResult> {
    let width = bounds.width();
    let height = bounds.height();
    let mut pixels = print_window_pixels(hwnd, width, height)?;
    include_owned_popups(hwnd, bounds, &mut pixels);
    write_png(path, width, height, &pixels)?;
    Ok(CaptureResult {
        width,
        height,
        media_type: "image/png",
        backend: "print_window",
        fallback_reason: None,
    })
}

fn print_window_pixels(hwnd: HWND, width: u32, height: u32) -> io::Result<Vec<u8>> {
    if width == 0 || height == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "print_window_empty_bounds",
        ));
    }
    let width_i32 = i32::try_from(width).map_err(io::Error::other)?;
    let height_i32 = i32::try_from(height).map_err(io::Error::other)?;
    unsafe {
        let source_dc = GetDC(hwnd);
        if source_dc.is_invalid() {
            return Err(io::Error::last_os_error());
        }
        let memory_dc = CreateCompatibleDC(source_dc);
        if memory_dc.is_invalid() {
            let _ = ReleaseDC(hwnd, source_dc);
            return Err(io::Error::last_os_error());
        }
        let bitmap = CreateCompatibleBitmap(source_dc, width_i32, height_i32);
        if bitmap.is_invalid() {
            let _ = DeleteDC(memory_dc);
            let _ = ReleaseDC(hwnd, source_dc);
            return Err(io::Error::last_os_error());
        }
        let previous = SelectObject(memory_dc, bitmap);
        let printed =
            PrintWindow(hwnd, memory_dc, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT)).as_bool();
        let row_bytes = width as usize * 4;
        let mut pixels = vec![0u8; row_bytes * height as usize];
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = std::mem::size_of_val(&info.bmiHeader) as u32;
        info.bmiHeader.biWidth = width_i32;
        info.bmiHeader.biHeight = -height_i32;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB.0;
        let copied = if printed {
            GetDIBits(
                memory_dc,
                bitmap,
                0,
                height,
                Some(pixels.as_mut_ptr().cast()),
                &mut info,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };
        let _ = SelectObject(memory_dc, previous);
        let _ = DeleteObject(bitmap);
        let _ = DeleteDC(memory_dc);
        let _ = ReleaseDC(hwnd, source_dc);
        if !printed || copied == 0 {
            return Err(io::Error::other("print_window_failed"));
        }
        validate_pixels(&pixels)?;
        Ok(pixels)
    }
}

fn popup_bounds(hwnd: HWND, owner: HWND, owner_pid: u32) -> Option<NativeRect> {
    let mut pid = 0;
    let mut rect = RECT::default();
    unsafe {
        if GetForegroundWindow() != owner
            || GetWindow(hwnd, GW_OWNER).ok() != Some(owner)
            || !IsWindowVisible(hwnd).as_bool()
            || IsHungAppWindow(hwnd).as_bool()
        {
            return None;
        }
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        if pid != owner_pid || style & WS_POPUP.0 == 0 || style & WS_CAPTION.0 == WS_CAPTION.0 {
            return None;
        }
        GetWindowRect(hwnd, &mut rect).ok()?;
    }
    Some(NativeRect {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    })
}

// A foreground menu may be rendered in a distinct, untitled popup. Capture the
// owned surface itself so another application's pixels never enter a window capture.
fn include_owned_popups(target: HWND, frame: NativeRect, pixels: &mut [u8]) {
    if unsafe { GetForegroundWindow() } != target {
        return;
    }
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(target, Some(&mut pid));
    }
    let mut current = target;
    for _ in 0..128 {
        let Ok(hwnd) = (unsafe { GetWindow(current, GW_HWNDPREV) }) else {
            break;
        };
        current = hwnd;
        let Some(bounds) = popup_bounds(hwnd, target, pid) else {
            continue;
        };
        let left = bounds.left.max(frame.left);
        let top = bounds.top.max(frame.top);
        let right = bounds.right.min(frame.right);
        let bottom = bounds.bottom.min(frame.bottom);
        if right <= left
            || bottom <= top
            || bounds.right <= bounds.left
            || bounds.bottom <= bounds.top
        {
            continue;
        }
        let width = bounds.width();
        let height = bounds.height();
        if u64::from(width) * u64::from(height) > 16 * 1024 * 1024 {
            continue;
        }
        let Ok(popup) = print_window_pixels(hwnd, width, height) else {
            continue;
        };
        if popup_bounds(hwnd, target, pid) != Some(bounds) {
            continue;
        }
        let bytes = (right - left) as usize * 4;
        for y in top..bottom {
            let src =
                ((y - bounds.top) as usize * width as usize + (left - bounds.left) as usize) * 4;
            let dst = ((y - frame.top) as usize * frame.width() as usize
                + (left - frame.left) as usize)
                * 4;
            pixels[dst..dst + bytes].copy_from_slice(&popup[src..src + bytes]);
        }
    }
}

fn validate_pixels(pixels: &[u8]) -> io::Result<()> {
    let visible = pixels
        .chunks_exact(4)
        .any(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0);
    if visible {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "capture_empty_or_black_frame",
        ))
    }
}

fn write_png(path: &Path, width: u32, height: u32, pixels: &[u8]) -> io::Result<()> {
    let row_bytes = (width as usize)
        .checked_mul(4)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "PNG row is too large"))?;
    let expected = row_bytes
        .checked_mul(height as usize)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "PNG image is too large"))?;
    if width == 0 || height == 0 || pixels.len() != expected {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid BGRA screenshot dimensions",
        ));
    }
    let encoded_row_bytes = (width as usize)
        .checked_mul(3)
        .and_then(|value| value.checked_add(1))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "PNG row is too large"))?;
    let raw_capacity = encoded_row_bytes
        .checked_mul(height as usize)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "PNG image is too large"))?;
    let mut raw = Vec::with_capacity(raw_capacity);
    for row in pixels.chunks_exact(row_bytes) {
        raw.push(0);
        for pixel in row.chunks_exact(4) {
            raw.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
        }
    }
    let compressed = compress_to_vec_zlib(&raw, 6);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    let output_capacity = compressed
        .len()
        .checked_add(57)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "PNG image is too large"))?;
    let mut output = Vec::with_capacity(output_capacity);
    output.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    write_png_chunk(&mut output, b"IHDR", &ihdr)?;
    write_png_chunk(&mut output, b"IDAT", &compressed)?;
    write_png_chunk(&mut output, b"IEND", &[])?;
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "capture path has no parent"))?;
    fs::create_dir_all(parent)?;
    let temporary = path.with_extension("png.tmp");
    let mut file = File::create(&temporary)?;
    file.write_all(&output)?;
    file.sync_all()?;
    drop(file);
    fs::rename(temporary, path)
}

fn write_png_chunk(output: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) -> io::Result<()> {
    let length = u32::try_from(data.len()).map_err(io::Error::other)?;
    output.extend_from_slice(&length.to_be_bytes());
    output.extend_from_slice(kind);
    output.extend_from_slice(data);
    let mut crc_input = Vec::with_capacity(kind.len() + data.len());
    crc_input.extend_from_slice(kind);
    crc_input.extend_from_slice(data);
    output.extend_from_slice(&crc32(&crc_input).to_be_bytes());
    Ok(())
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

struct WinRtApartment;

impl WinRtApartment {
    fn initialize() -> io::Result<Self> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED).map_err(windows_error)? };
        Ok(Self)
    }
}

impl Drop for WinRtApartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

fn windows_error(error: windows::core::Error) -> io::Error {
    io::Error::other(error.to_string())
}

#[cfg(test)]
mod tests {
    use std::io;

    use miniz_oxide::inflate::decompress_to_vec_zlib;

    use super::{crc32, validate_pixels, with_fallback_reason, write_png, CaptureResult};

    #[test]
    fn black_frames_are_diagnostic_failures() {
        assert!(validate_pixels(&[0; 16]).is_err());
        assert!(validate_pixels(&[0, 0, 1, 255]).is_ok());
    }

    #[test]
    fn png_crc_matches_the_standard_vector() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn png_dimensions_and_rgb_pixels_are_encoded() {
        let root = std::env::temp_dir().join("adh-stage3-png-test");
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("two-by-one.png");
        write_png(&path, 2, 1, &[1, 2, 3, 255, 4, 5, 6, 255]).unwrap();
        let bytes = std::fs::read(path).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(u32::from_be_bytes(bytes[16..20].try_into().unwrap()), 2);
        assert_eq!(u32::from_be_bytes(bytes[20..24].try_into().unwrap()), 1);
        let idat_length = u32::from_be_bytes(bytes[33..37].try_into().unwrap()) as usize;
        assert_eq!(&bytes[37..41], b"IDAT");
        let raw = decompress_to_vec_zlib(&bytes[41..41 + idat_length]).unwrap();
        assert_eq!(raw, [0, 3, 2, 1, 6, 5, 4]);
    }

    #[test]
    fn print_window_fallback_preserves_the_primary_failure_reason() {
        let result = with_fallback_reason(
            CaptureResult {
                width: 10,
                height: 20,
                media_type: "image/png",
                backend: "print_window",
                fallback_reason: None,
            },
            &io::Error::other("wgc_frame_timeout"),
        );
        assert_eq!(result.fallback_reason.as_deref(), Some("wgc_frame_timeout"));
    }
}
