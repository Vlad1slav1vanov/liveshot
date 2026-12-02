use anyhow::{Context, Result, ensure};
use std::{mem::size_of, slice};
use windows::{
    Win32::{
        Foundation::{HMODULE, HWND},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_UNKNOWN,
            Direct3D11::{
                D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_FLAG, D3D11_MAP_READ,
                D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
                D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11DeviceContext, ID3D11Texture2D,
            },
            Dwm::{DWM_TIMING_INFO, DwmGetCompositionTimingInfo},
            Dxgi::{
                Common::{
                    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_ROTATION_IDENTITY, DXGI_SAMPLE_DESC,
                },
                CreateDXGIFactory1, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
                IDXGIAdapter1, IDXGIFactory1, IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource,
            },
        },
    },
    core::Interface,
};

use crate::window::interaction_trace::{MARKER_ID_MASK, MARKER_TAG, MARKER_WIDTH};

#[derive(Clone, Copy)]
pub(super) struct Mode {
    pub width: i32,
    pub height: i32,
    pub vblank: u64,
    pub period: u64,
}

pub(super) struct DesktopFrame {
    pub ticks: u64,
    pub marker: Option<u32>,
    pub accumulated: u32,
}

pub(super) struct Desktop {
    pub mode: Mode,
    output: IDXGIOutputDuplication,
    context: ID3D11DeviceContext,
    row: ID3D11Texture2D,
}

impl Desktop {
    pub(super) fn primary() -> Result<Self> {
        // The benchmark renders on the primary display, which has origin (0, 0).
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
            let primary = (0..)
                .map_while(|index| factory.EnumAdapters1(index).ok())
                .find_map(|adapter| {
                    let output = (0..)
                        .map_while(|index| adapter.EnumOutputs(index).ok())
                        .find(|output| {
                            output.GetDesc().is_ok_and(|desc| {
                                desc.AttachedToDesktop.as_bool()
                                    && desc.DesktopCoordinates.left == 0
                                    && desc.DesktopCoordinates.top == 0
                            })
                        })?;
                    Some((adapter, output))
                })
                .context("No primary DXGI output")?;
            let (adapter, output) = primary;
            let output: IDXGIOutput1 = output.cast()?;
            let mut device = None;
            let mut context = None;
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
            let device = device.context("Missing D3D11 device")?;
            let context = context.context("Missing D3D11 context")?;
            let output = output.DuplicateOutput(&device)?;
            let desc = output.GetDesc();
            ensure!(
                desc.Rotation == DXGI_MODE_ROTATION_IDENTITY,
                "Use a landscape display"
            );
            ensure!(
                desc.ModeDesc.Width >= MARKER_WIDTH as u32,
                "Display is too narrow"
            );

            let mut row = None;
            device.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: MARKER_WIDTH as u32,
                    Height: 1,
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
                Some(&mut row),
            )?;

            let mut timing = DWM_TIMING_INFO {
                cbSize: size_of::<DWM_TIMING_INFO>() as u32,
                ..Default::default()
            };
            DwmGetCompositionTimingInfo(HWND::default(), &mut timing)?;
            ensure!(
                timing.qpcRefreshPeriod != 0,
                "DWM did not report a refresh period"
            );
            Ok(Self {
                mode: Mode {
                    width: desc.ModeDesc.Width.try_into()?,
                    height: desc.ModeDesc.Height.try_into()?,
                    vblank: timing.qpcVBlank,
                    period: timing.qpcRefreshPeriod,
                },
                output,
                context,
                row: row.context("Missing D3D11 staging row")?,
            })
        }
    }

    pub(super) fn next(&self) -> Result<Option<DesktopFrame>> {
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource = None;
        // A short timeout lets the observer stop promptly when a run ends.
        match unsafe { self.output.AcquireNextFrame(25, &mut info, &mut resource) } {
            Ok(()) => {}
            Err(error) if error.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(None),
            Err(error) => return Err(error.into()),
        }
        let result = if info.LastPresentTime > 0 {
            self.read_marker(resource).map(|marker| {
                Some(DesktopFrame {
                    ticks: info.LastPresentTime as u64,
                    marker,
                    accumulated: info.AccumulatedFrames,
                })
            })
        } else {
            Ok(None)
        };
        unsafe { self.output.ReleaseFrame()? };
        result
    }

    fn read_marker(&self, resource: Option<IDXGIResource>) -> Result<Option<u32>> {
        let desktop: ID3D11Texture2D = resource.context("Missing composed desktop")?.cast()?;
        let bounds = D3D11_BOX {
            right: MARKER_WIDTH as u32,
            bottom: 1,
            back: 1,
            ..Default::default()
        };
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // Read only the marker row. Keep the staging row mapped until it has been decoded.
        let marker = unsafe {
            self.context
                .CopySubresourceRegion(&self.row, 0, 0, 0, 0, &desktop, 0, Some(&bounds));
            self.context
                .Map(&self.row, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let pixels = slice::from_raw_parts(mapped.pData.cast::<u32>(), MARKER_WIDTH);
            let marker = decode_marker(pixels);
            self.context.Unmap(&self.row, 0);
            marker
        };
        Ok(marker)
    }
}

fn decode_marker(row: &[u32]) -> Option<u32> {
    let mut marker = 0;
    for (index, &pixel) in row.iter().enumerate() {
        match pixel & 0x00ff_ffff {
            0 => {}
            0x00ff_ffff => marker |= 1 << index,
            _ => return None,
        }
    }
    (marker & !MARKER_ID_MASK == MARKER_TAG).then_some(marker & MARKER_ID_MASK)
}
