use super::*;
use anyhow::{Context, ensure};
use windows::{
    Foundation::TypedEventHandler,
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE, Direct3D11::*, Dxgi::IDXGIDevice, Gdi::HMONITOR,
        },
        System::WinRT::{
            Direct3D11::*, Graphics::Capture::IGraphicsCaptureItemInterop, RO_INIT_MULTITHREADED,
            RoInitialize, RoUninitialize,
        },
    },
    core::{Interface, factory},
};
#[derive(Clone, Copy, Debug)]
pub struct Display {
    pub hmonitor: usize,
}

pub(super) fn run(feed: Arc<Feed>, Display { hmonitor: monitor }: Display, fps: u32) -> Result<()> {
    // The dedicated worker owns both the apartment and the immediate D3D context.
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    let result = capture(feed, monitor, fps);
    unsafe {
        RoUninitialize();
    }
    result
}

fn capture(feed: Arc<Feed>, monitor: usize, fps: u32) -> Result<()> {
    ensure!(
        GraphicsCaptureSession::IsSupported()?,
        "Windows screen capture is unavailable"
    );
    let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    // SAFETY: Winit provides the HMONITOR. Windows validates it. Output
    // pointers below are live, thread-local storage.
    let mut device = None;
    let mut context = None;
    let item: GraphicsCaptureItem = unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
        interop.CreateForMonitor(HMONITOR(monitor as _))?
    };
    let device = device.context("D3D11 device unavailable")?;
    let context = context.context("D3D11 context unavailable")?;
    let d3d: IDirect3DDevice =
        unsafe { CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)?.cast()? };
    let size = item.Size()?;
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
        &d3d,
        DirectXPixelFormat::B8G8R8A8UIntNormalized,
        2,
        size,
    )?;
    let session = pool.CreateCaptureSession(&item)?;
    let wake = thread::current();
    let arrived = pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
        wake.unpark();
        Ok(())
    }))?;
    let closed = feed.clone();
    let token = item.Closed(&TypedEventHandler::new(move |_, _| {
        closed.fail("The captured display closed.");
        Ok(())
    }))?;
    let mut staging = None;
    let mut next = Instant::now();
    session.StartCapture()?;
    while !feed.done() {
        thread::park_timeout(Duration::from_millis(100));
        let Ok(frame) = pool.TryGetNextFrame() else {
            continue;
        };
        let actual = frame.ContentSize()?;
        ensure!(
            actual == size,
            "Display size changed. Select the area again."
        );
        let now = Instant::now();
        if now >= next && feed.needs_pixels() {
            let period = Duration::from_secs_f64(1. / fps as f64);
            next = if now.duration_since(next) > period {
                now + period
            } else {
                next + period
            };
            let surface: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
            // SAFETY: both textures share a device, size and format. The
            // mapped allocation's rows are valid until Unmap on this thread.
            unsafe {
                let texture: ID3D11Texture2D = surface.GetInterface()?;
                if staging.is_none() {
                    let mut desc = D3D11_TEXTURE2D_DESC::default();
                    texture.GetDesc(&mut desc);
                    ensure!(
                        desc.Width == size.Width as u32 && desc.Height == size.Height as u32,
                        "Unexpected texture dimensions"
                    );
                    desc.BindFlags = 0;
                    desc.MiscFlags = 0;
                    desc.Usage = D3D11_USAGE_STAGING;
                    desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                    device.CreateTexture2D(&desc, None, Some(&mut staging))?;
                }
                let dst = staging
                    .as_ref()
                    .context("D3D11 staging texture unavailable")?;
                context.CopyResource(dst, &texture);
                let mut mapping = D3D11_MAPPED_SUBRESOURCE::default();
                context.Map(dst, 0, D3D11_MAP_READ, 0, Some(&mut mapping))?;
                let stride = mapping.RowPitch as usize;
                let bytes =
                    std::slice::from_raw_parts(mapping.pData.cast(), stride * size.Height as usize);
                feed.push(size.Width as u32, size.Height as u32, stride, bytes);
                context.Unmap(dst, 0);
            }
        }
        frame.Close()?;
    }
    pool.RemoveFrameArrived(arrived)?;
    item.RemoveClosed(token)?;
    session.Close()?;
    pool.Close()?;
    Ok(())
}
