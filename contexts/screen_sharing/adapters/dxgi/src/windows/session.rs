//! DXGI duplication session: device/output setup, frame acquisition and readback.

use screen_sharing_app::ports::MediaServiceError;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1,
    D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device,
    ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ERROR_ACCESS_DENIED, DXGI_ERROR_ACCESS_LOST, DXGI_OUTDUPL_FRAME_INFO,
    IDXGIAdapter1, IDXGIDevice, IDXGIFactory1, IDXGIOutput, IDXGIOutput1, IDXGIOutputDuplication,
    IDXGIResource,
};
use windows::core::Interface;

use crate::frame::FrameAcquireStatus;
use crate::geometry::copy_bgra_rows;
use crate::output::{
    DxgiOutputDescriptor, DxgiOutputRect, DxgiOutputTarget, output_device_name, select_best_index,
};
use crate::windows::DxgiTarget;

/// One live Desktop Duplication session.
pub(crate) struct DxgiSession {
    _factory: IDXGIFactory1,
    _adapter: IDXGIAdapter1,
    _output: IDXGIOutput,
    _output1: IDXGIOutput1,
    _device: ID3D11Device,
    context: ID3D11DeviceContext,
    duplication: IDXGIOutputDuplication,
    staging: ID3D11Texture2D,
    bounds: DxgiOutputRect,
}

impl DxgiSession {
    /// Creates the factory, picks the output and duplicates it.
    pub(crate) fn create(target: &DxgiTarget) -> Result<Self, MediaServiceError> {
        #[allow(unsafe_code)] // Win32 FFI
        let factory = unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }
            .map_err(|error| media_error(format!("cannot create DXGI factory: {error}")))?;

        let entries = collect_output_entries(&factory);
        if entries.is_empty() {
            return Err(media_error("no DXGI adapters or outputs are available"));
        }

        let selected = select_entry(&entries, target);
        let adapter = entries[selected].adapter.clone();
        let output = entries[selected].output.clone();
        let bounds = entries[selected].descriptor.bounds;
        if !bounds.is_valid() {
            return Err(media_error("selected DXGI output has empty bounds"));
        }

        let (device, context) = create_device(&adapter)?;

        let output1 = output
            .cast::<IDXGIOutput1>()
            .map_err(|error| media_error(format!("cannot query IDXGIOutput1: {error}")))?;

        #[allow(unsafe_code)] // Win32 FFI
        let duplication = unsafe { output1.DuplicateOutput(&device) }
            .map_err(|error| media_error(format!("DuplicateOutput failed: {error}")))?;

        let staging = create_staging_texture(&device, &bounds)?;
        raise_gpu_thread_priority(&device);

        Ok(Self {
            _factory: factory,
            _adapter: adapter,
            _output: output,
            _output1: output1,
            _device: device,
            context,
            duplication,
            staging,
            bounds,
        })
    }

    /// Desktop bounds of the duplicated output.
    pub(crate) fn bounds(&self) -> DxgiOutputRect {
        self.bounds
    }

    /// Acquires one frame and copies it into the staging texture.
    pub(crate) fn acquire_and_copy(
        &self,
        timeout_ms: u32,
        has_captured: &mut bool,
    ) -> FrameAcquireStatus {
        let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;

        #[allow(unsafe_code)] // Win32 FFI
        let acquired = unsafe {
            self.duplication
                .AcquireNextFrame(timeout_ms, &raw mut frame_info, &raw mut resource)
        };

        match acquired {
            Ok(()) => {
                let mut copied = false;
                if let Some(resource) = resource {
                    if let Ok(texture) = resource.cast::<ID3D11Texture2D>() {
                        #[allow(unsafe_code)] // Win32 FFI
                        unsafe {
                            self.context.CopyResource(&self.staging, &texture);
                        }
                        copied = true;
                        *has_captured = true;
                    }
                }
                // Release even when the resource could not be copied: DXGI
                // requires exactly one release per successful acquire.
                #[allow(unsafe_code)] // Win32 FFI
                unsafe {
                    drop(self.duplication.ReleaseFrame());
                }
                if copied {
                    FrameAcquireStatus::NewFrame
                } else {
                    FrameAcquireStatus::NoFrame
                }
            }
            Err(error) => {
                if error.code() == DXGI_ERROR_ACCESS_LOST
                    || error.code() == DXGI_ERROR_ACCESS_DENIED
                {
                    FrameAcquireStatus::AccessLost
                } else {
                    FrameAcquireStatus::NoFrame
                }
            }
        }
    }

    /// Maps the staging texture and repacks its rows into tight BGRA.
    pub(crate) fn read_staging_bgra(&self) -> Option<Vec<u8>> {
        let width = usize::try_from(self.bounds.width).ok()?;
        let height = usize::try_from(self.bounds.height).ok()?;
        if width == 0 || height == 0 {
            return None;
        }

        let mut mapped = windows::Win32::Graphics::Direct3D11::D3D11_MAPPED_SUBRESOURCE::default();
        #[allow(unsafe_code)] // Win32 FFI
        unsafe {
            self.context
                .Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&raw mut mapped))
        }
        .ok()?;

        let packed = read_mapped(&mapped, width, height);

        #[allow(unsafe_code)] // Win32 FFI
        unsafe {
            self.context.Unmap(&self.staging, 0);
        }
        packed
    }
}

struct OutputEntry {
    adapter: IDXGIAdapter1,
    output: IDXGIOutput,
    descriptor: DxgiOutputDescriptor,
}

fn collect_output_entries(factory: &IDXGIFactory1) -> Vec<OutputEntry> {
    let mut entries: Vec<OutputEntry> = Vec::new();
    let mut adapter_index = 0_u32;
    loop {
        #[allow(unsafe_code)] // Win32 FFI
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(adapter_index) }) else {
            break;
        };
        let mut output_index = 0_u32;
        loop {
            #[allow(unsafe_code)] // Win32 FFI
            let Ok(output) = (unsafe { adapter.EnumOutputs(output_index) }) else {
                break;
            };
            #[allow(unsafe_code)] // Win32 FFI
            let Ok(description) = (unsafe { output.GetDesc() }) else {
                output_index += 1;
                continue;
            };
            let coordinates = description.DesktopCoordinates;
            entries.push(OutputEntry {
                adapter: adapter.clone(),
                output,
                descriptor: DxgiOutputDescriptor {
                    adapter_index: i32::try_from(adapter_index).unwrap_or(i32::MAX),
                    output_index: i32::try_from(output_index).unwrap_or(i32::MAX),
                    device_name: output_device_name(&description.DeviceName),
                    bounds: DxgiOutputRect::new(
                        coordinates.left,
                        coordinates.top,
                        coordinates.right - coordinates.left,
                        coordinates.bottom - coordinates.top,
                    ),
                },
            });
            output_index += 1;
        }
        adapter_index += 1;
    }
    entries
}

fn select_entry(entries: &[OutputEntry], target: &DxgiTarget) -> usize {
    let descriptors: Vec<DxgiOutputDescriptor> = entries
        .iter()
        .map(|entry| entry.descriptor.clone())
        .collect();
    let selection = DxgiOutputTarget {
        device_name: target.device_name.clone(),
        monitor_index: target.monitor_index,
        bounds: target.bounds,
    };
    // The reference falls back to adapter 0 / output 0, which is the first
    // enumerated entry.
    select_best_index(&descriptors, &selection).unwrap_or(0)
}

fn create_device(
    adapter: &IDXGIAdapter1,
) -> Result<(ID3D11Device, ID3D11DeviceContext), MediaServiceError> {
    let feature_levels = [
        D3D_FEATURE_LEVEL_11_1,
        D3D_FEATURE_LEVEL_11_0,
        D3D_FEATURE_LEVEL_10_1,
        D3D_FEATURE_LEVEL_10_0,
    ];
    let mut device: Option<ID3D11Device> = None;
    let mut context: Option<ID3D11DeviceContext> = None;
    #[allow(unsafe_code)] // Win32 FFI
    unsafe {
        D3D11CreateDevice(
            adapter,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&feature_levels),
            D3D11_SDK_VERSION,
            Some(&raw mut device),
            None,
            Some(&raw mut context),
        )
    }
    .map_err(|error| media_error(format!("cannot create the Direct3D 11 device: {error}")))?;

    let device = device.ok_or_else(|| media_error("Direct3D 11 returned a null device"))?;
    let context = context.ok_or_else(|| media_error("Direct3D 11 returned a null context"))?;
    Ok((device, context))
}

fn raise_gpu_thread_priority(device: &ID3D11Device) {
    if let Ok(dxgi_device) = device.cast::<IDXGIDevice>() {
        #[allow(unsafe_code)] // Win32 FFI
        unsafe {
            drop(dxgi_device.SetGPUThreadPriority(7));
        }
    }
}

fn create_staging_texture(
    device: &ID3D11Device,
    bounds: &DxgiOutputRect,
) -> Result<ID3D11Texture2D, MediaServiceError> {
    let description = D3D11_TEXTURE2D_DESC {
        Width: u32::try_from(bounds.width)
            .map_err(|_| media_error("DXGI output width is not representable"))?,
        Height: u32::try_from(bounds.height)
            .map_err(|_| media_error("DXGI output height is not representable"))?,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: u32::try_from(D3D11_CPU_ACCESS_READ.0).unwrap_or(0),
        MiscFlags: 0,
    };

    let mut texture: Option<ID3D11Texture2D> = None;
    #[allow(unsafe_code)] // Win32 FFI
    unsafe { device.CreateTexture2D(&raw const description, None, Some(&raw mut texture)) }
        .map_err(|error| media_error(format!("cannot create the staging texture: {error}")))?;
    texture.ok_or_else(|| media_error("Direct3D 11 returned a null staging texture"))
}

#[allow(unsafe_code)] // Win32 FFI
fn read_mapped(
    mapped: &windows::Win32::Graphics::Direct3D11::D3D11_MAPPED_SUBRESOURCE,
    width: usize,
    height: usize,
) -> Option<Vec<u8>> {
    if mapped.pData.is_null() {
        return None;
    }
    let row_pitch = usize::try_from(mapped.RowPitch).ok()?;
    let source_len = row_pitch.checked_mul(height)?;
    // SAFETY: Map guarantees `pData` points to `RowPitch * height` readable bytes.
    let source = unsafe { std::slice::from_raw_parts(mapped.pData.cast::<u8>(), source_len) };
    Some(copy_bgra_rows(source, row_pitch, width, height))
}

fn media_error(message: impl Into<String>) -> MediaServiceError {
    MediaServiceError::new(message)
}
