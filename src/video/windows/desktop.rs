use super::super::{
    Target,
    cursor::{Cursor, Shape},
    frame::{Frame, Rotation},
};
use anyhow::{Context, Result, ensure};
use std::slice;
use tiny_skia::IntSize;
use windows::{
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_UNKNOWN,
            Direct3D11::*,
            Dwm::DwmFlush,
            Dxgi::{Common::*, *},
        },
    },
    core::Interface,
};

pub(super) struct Desktop {
    duplication: IDXGIOutputDuplication,
    readback: Readback,
    rotation: Rotation,
    background: Frame,
    cursor: Option<Cursor>,
    position: Option<(i32, i32)>,
}

impl Desktop {
    pub fn new(target: Target) -> Result<(Self, Frame)> {
        let (adapter, output, desc, size) = output_for(&target)?;
        let rotation = match desc.Rotation {
            DXGI_MODE_ROTATION_IDENTITY | DXGI_MODE_ROTATION_UNSPECIFIED => Rotation::Upright,
            DXGI_MODE_ROTATION_ROTATE90 => Rotation::Right,
            DXGI_MODE_ROTATION_ROTATE180 => Rotation::Inverted,
            DXGI_MODE_ROTATION_ROTATE270 => Rotation::Left,
            _ => anyhow::bail!("Неизвестный поворот дисплея"),
        };
        let background = Frame::new(size, target.selection)?;
        let frame = Frame::new(size, target.selection)?;
        let rect = frame.surface_rect(size, rotation);
        let output: IDXGIOutput1 = output.cast()?;
        let (mut device, mut context) = (None, None);
        unsafe {
            D3D11CreateDevice(
                &adapter as &IDXGIAdapter1,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_FLAG(0),
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let device = device.context("Устройство D3D11 недоступно")?;
            let duplication = output.DuplicateOutput(&device)?;
            let context = context.context("Контекст D3D11 недоступен")?;
            Ok((
                Self {
                    duplication,
                    readback: Readback::new(&device, context, rect)?,
                    rotation,
                    background,
                    cursor: None,
                    position: None,
                },
                frame,
            ))
        }
    }

    pub fn poll(&mut self, frame: &mut Frame, ready: &mut bool) -> Result<bool> {
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource = None;
        match unsafe {
            self.duplication
                .AcquireNextFrame(0, &mut info, &mut resource)
        } {
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(false),
            other => other.context("Монитор записи DXGI недоступен")?,
        }
        let result = self.read_frame(&info, resource, frame, ready);
        unsafe { self.duplication.ReleaseFrame()? };
        result.map(|()| true)
    }

    fn read_frame(
        &mut self,
        info: &DXGI_OUTDUPL_FRAME_INFO,
        resource: Option<IDXGIResource>,
        frame: &mut Frame,
        ready: &mut bool,
    ) -> Result<()> {
        if info.LastPresentTime != 0 || !*ready {
            let image: ID3D11Texture2D =
                resource.context("Нет поверхности рабочего стола")?.cast()?;
            self.readback
                .copy(&image, &mut self.background, self.rotation)?;
            *ready = true;
        }
        if info.LastMouseUpdateTime != 0 {
            self.position = info.PointerPosition.Visible.as_bool().then(|| {
                let p = info.PointerPosition.Position;
                (p.x, p.y)
            });
        }
        if info.PointerShapeBufferSize > 0 {
            let mut shape = DXGI_OUTDUPL_POINTER_SHAPE_INFO::default();
            let mut data = vec![0; info.PointerShapeBufferSize as usize];
            let mut used = 0;
            unsafe {
                self.duplication.GetFramePointerShape(
                    info.PointerShapeBufferSize,
                    data.as_mut_ptr().cast(),
                    &mut used,
                    &mut shape,
                )?
            };
            data.truncate(used as usize);
            let kind = match DXGI_OUTDUPL_POINTER_SHAPE_TYPE(shape.Type as i32) {
                DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR => Shape::Color,
                DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR => Shape::Masked,
                DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME => Shape::Mono,
                _ => anyhow::bail!("Неизвестная форма курсора DXGI"),
            };
            self.cursor = Some(Cursor {
                shape: kind,
                width: shape.Width as usize,
                height: shape.Height as usize,
                pitch: shape.Pitch as usize,
                data,
            });
        }
        frame.pixels.copy_from_slice(&self.background.pixels);
        if let (Some(cursor), Some(position)) = (&self.cursor, self.position) {
            cursor.draw(frame, position)?;
        }
        Ok(())
    }
}

// Both capture paths crop on the GPU. Only DXGI needs manual rotation.
pub(super) struct Readback {
    context: ID3D11DeviceContext,
    staging: ID3D11Texture2D,
    region: D3D11_BOX,
}

impl Readback {
    pub fn new(
        device: &ID3D11Device,
        context: ID3D11DeviceContext,
        rect: tiny_skia::IntRect,
    ) -> Result<Self> {
        let mut staging = None;
        unsafe {
            device.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: rect.width(),
                    Height: rect.height(),
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_STAGING,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut staging),
            )?;
            let region = D3D11_BOX {
                left: rect.x() as u32,
                top: rect.y() as u32,
                right: rect.right() as u32,
                bottom: rect.bottom() as u32,
                front: 0,
                back: 1,
            };

            Ok(Self {
                context,
                staging: staging.context("Буфер DXGI недоступен")?,
                region,
            })
        }
    }

    pub fn copy(
        &self,
        image: &ID3D11Texture2D,
        frame: &mut Frame,
        rotation: Rotation,
    ) -> Result<()> {
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            self.context.CopySubresourceRegion(
                &self.staging,
                0,
                0,
                0,
                0,
                image,
                0,
                Some(&self.region),
            );
            self.context
                .Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let rows = self.region.bottom - self.region.top;
            let bytes = slice::from_raw_parts(
                mapped.pData.cast::<u8>(),
                mapped.RowPitch as usize * rows as usize,
            );
            let result = frame.copy_region(bytes, mapped.RowPitch as usize, rotation);
            self.context.Unmap(&self.staging, 0);
            result
        }
    }
}

pub(super) fn output_for(
    target: &Target,
) -> Result<(IDXGIAdapter1, IDXGIOutput, DXGI_OUTPUT_DESC, IntSize)> {
    let (handle, device_name, bounds) = target.display.identity();
    // Wait for the hide operation to reach the compositor before opening a fresh duplication.
    unsafe {
        DwmFlush()?;
    }
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1()? };
    let (adapter, output, desc) = (0..)
        .map_while(|i| unsafe { factory.EnumAdapters1(i).ok() })
        .find_map(|adapter| {
            let (output, desc) = (0..)
                .map_while(|i| unsafe { adapter.EnumOutputs(i).ok() })
                .find_map(|output| {
                    let desc = unsafe { output.GetDesc().ok()? };
                    let r = desc.DesktopCoordinates;
                    (desc.AttachedToDesktop.as_bool()
                        && desc.Monitor.0 as usize == handle
                        && desc.DeviceName == device_name
                        && [r.left, r.top, r.right, r.bottom] == bounds)
                        .then_some((output, desc))
                })?;
            Some((adapter, output, desc))
        })
        .context("Исходный монитор отключён или изменился")?;
    let size = IntSize::from_wh(
        (bounds[2] - bounds[0]).try_into()?,
        (bounds[3] - bounds[1]).try_into()?,
    )
    .context("Недопустимый размер дисплея")?;
    ensure!(
        target.expected_size.is_none_or(|s| s == size),
        "Изменился размер дисплея"
    );

    Ok((adapter, output, desc, size))
}
