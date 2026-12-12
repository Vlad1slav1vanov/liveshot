//! DXGI may deliver a pointer already blended into a desktop frame. Use a
//! separate Windows Graphics Capture stream only when the user opted out.
use super::{
    super::{
        Target,
        frame::{Frame, Rotation},
    },
    desktop::{Readback, output_for},
};
use anyhow::{Context, Result, ensure};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use windows::{
    Foundation::TypedEventHandler,
    Graphics::{
        Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession},
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::HMODULE,
        Graphics::{Direct3D::D3D_DRIVER_TYPE_UNKNOWN, Direct3D11::*, Dxgi::IDXGIDevice},
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
            RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize,
        },
    },
    core::{Error, Interface, factory},
};

// Created and dropped on the recording worker after COM initialization.
struct Runtime;
impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

pub(super) struct Cursorless {
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
    item: GraphicsCaptureItem,
    token: i64,
    closed: Arc<AtomicBool>,
    expected: SizeInt32,
    display: crate::capture::RecordingDisplay,
    readback: Readback,
    _runtime: Runtime,
}

impl Cursorless {
    pub fn new(target: Target) -> Result<(Self, Frame)> {
        let (adapter, _, output, size) = output_for(&target)?;
        let frame = Frame::new(size, target.selection)?;
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        let runtime = Runtime;
        ensure!(
            GraphicsCaptureSession::IsSupported()?,
            "Захват монитора недоступен"
        );
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = unsafe { interop.CreateForMonitor(output.Monitor)? };
        let expected = item.Size()?;
        ensure!(
            (expected.Width, expected.Height) == (size.width() as i32, size.height() as i32),
            "Размер источника не совпадает с размером дисплея"
        );
        let (mut device, mut context) = (None, None);
        unsafe {
            D3D11CreateDevice(
                &adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
        }
        let device = device.context("Устройство D3D11 недоступно")?;
        let readback = Readback::new(
            &device,
            context.context("Контекст D3D11 недоступен")?,
            frame.rect,
        )?;
        let dxgi: IDXGIDevice = device.cast()?;
        let device: IDirect3DDevice =
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? }.cast()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            expected,
        )?;
        let session = pool.CreateCaptureSession(&item)?;
        let closed = Arc::new(AtomicBool::new(false));
        let flag = closed.clone();
        let token = item.Closed(&TypedEventHandler::new(move |_, _| {
            flag.store(true, Ordering::Release);
            Ok(())
        }))?;
        let source = Self {
            session,
            pool,
            item,
            token,
            closed,
            expected,
            display: target.display,
            readback,
            _runtime: runtime,
        };
        source.session.SetIsCursorCaptureEnabled(false)?;
        ensure!(
            !source.session.IsCursorCaptureEnabled()?,
            "Не удалось отключить запись курсора"
        );
        source.session.StartCapture()?;
        Ok((source, frame))
    }

    pub fn poll(&mut self, frame: &mut Frame) -> Result<bool> {
        self.display.validate()?;
        ensure!(
            !self.closed.load(Ordering::Acquire),
            "Монитор записи отключён"
        );
        let sample = match self.pool.TryGetNextFrame() {
            Ok(sample) => sample,
            // A successful WinRT call with a null interface means no new frame.
            Err(e) if e.code() == Error::empty().code() => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        ensure!(
            sample.ContentSize()? == self.expected,
            "Изменился размер монитора"
        );
        let surface: IDirect3DDxgiInterfaceAccess = sample.Surface()?.cast()?;
        let image: ID3D11Texture2D = unsafe { surface.GetInterface()? };
        self.readback.copy(&image, frame, Rotation::Upright)?;
        sample.Close()?;
        Ok(true)
    }
}

impl Drop for Cursorless {
    fn drop(&mut self) {
        let _ = self.item.RemoveClosed(self.token);
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
