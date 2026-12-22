//! A wgpu device without a window (headless bake, MCP server, tests) and reading textures back.

use std::future::Future;
use std::pin::pin;
use std::sync::mpsc;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

use thiserror::Error;

/// Largest texture edge requested from the device, the same as the application asks for
/// (`crates/app/src/main.rs`). Larger bakes are rendered in tiles.
pub const MAX_TEXTURE_DIMENSION: u32 = 8192;

#[derive(Debug, Error)]
pub enum GpuError {
    #[error("no graphics adapter found: {0}")]
    NoAdapter(String),
    #[error("the graphics device could not be created: {0}")]
    NoDevice(String),
    #[error("reading back from the graphics card failed: {0}")]
    Readback(String),
    #[error("the graphics card reported an error: {0}")]
    Device(String),
}

/// A device that belongs to nobody else: for the headless mode and for tests.
pub struct HeadlessGpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    /// Name and backend of the adapter, for log lines.
    pub info: wgpu::AdapterInfo,
}

impl HeadlessGpu {
    /// Creates a device without a surface on the fastest adapter.
    ///
    /// Backends: DX12, then the others, or what `WGPU_BACKEND` names. Validation errors
    /// are logged instead of aborting the process (wgpu panics on uncaptured errors
    /// otherwise).
    pub fn new() -> Result<Self, GpuError> {
        // DX12 first, like the application (the same shader compiler, the same rasteriser),
        // then whatever else is there. `WGPU_BACKEND` overrides the order.
        let attempts = match wgpu::Backends::from_env() {
            Some(backends) => vec![backends],
            None => vec![
                wgpu::Backends::DX12,
                wgpu::Backends::VULKAN | wgpu::Backends::METAL | wgpu::Backends::GL,
            ],
        };
        let mut adapter = Err(GpuError::NoAdapter("no backend enabled".into()));
        for backends in attempts {
            let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
            descriptor.backends = backends;
            let instance = wgpu::Instance::new(descriptor);
            adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: false,
                compatible_surface: None,
                ..Default::default()
            }))
            .map_err(|e| GpuError::NoAdapter(e.to_string()));
            if adapter.is_ok() {
                break;
            }
        }
        let adapter = adapter?;
        let info = adapter.get_info();
        let limit = adapter
            .limits()
            .max_texture_dimension_2d
            .min(MAX_TEXTURE_DIMENSION);
        // BC compression for the DDS textures of a scene, as the device of the window has it
        // (`main.rs`): a still of the 3D viewport without a window shows the same textures.
        // Only what the adapter can do, otherwise creating the device fails.
        let required_features = adapter.features() & wgpu::Features::TEXTURE_COMPRESSION_BC;
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("fasthairstrand headless device"),
            required_features,
            required_limits: wgpu::Limits {
                max_texture_dimension_2d: limit,
                ..wgpu::Limits::default()
            },
            ..Default::default()
        }))
        .map_err(|e| GpuError::NoDevice(e.to_string()))?;
        device.on_uncaptured_error(Arc::new(|error: wgpu::Error| {
            log::error!("wgpu: {error}");
        }));
        Ok(Self {
            device,
            queue,
            info,
        })
    }
}

impl HeadlessGpu {
    /// Runs `work` and turns a validation or out-of-memory error of the device into an
    /// error value (they are only logged otherwise).
    pub fn catch_errors<T>(&self, work: impl FnOnce() -> T) -> Result<T, GpuError> {
        catch_errors(&self.device, work)
    }
}

struct NoopWaker;

impl Wake for NoopWaker {
    fn wake(self: Arc<Self>) {}
}

/// Runs a wgpu future to completion. On native backends these futures are ready at once or
/// after a short wait inside wgpu; there is no event loop to return to, so spinning is fine.
pub(crate) fn block_on<F: Future>(future: F) -> F::Output {
    let waker = Waker::from(Arc::new(NoopWaker));
    let mut context = Context::from_waker(&waker);
    let mut future = pin!(future);
    loop {
        if let Poll::Ready(value) = future.as_mut().poll(&mut context) {
            return value;
        }
        std::thread::yield_now();
    }
}

/// Runs `work` and returns the first validation or out-of-memory error wgpu raised in it.
///
/// Error scopes are per thread, which is exactly what a bake on a worker thread needs: the
/// errors of the UI thread on the same device are not caught here.
pub(crate) fn catch_errors<T>(
    device: &wgpu::Device,
    work: impl FnOnce() -> T,
) -> Result<T, GpuError> {
    let memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let value = work();
    let validation = block_on(validation.pop());
    let memory = block_on(memory.pop());
    match validation.or(memory) {
        Some(error) => Err(GpuError::Device(error.to_string())),
        None => Ok(value),
    }
}

/// Bytes per row of a texture-to-buffer copy: wgpu wants multiples of 256.
pub(crate) fn padded_bytes_per_row(width: u32, bytes_per_pixel: u32) -> u32 {
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    (width * bytes_per_pixel).div_ceil(align) * align
}

/// A rectangle of a texture to read back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Copies `region` of a texture into a buffer and waits for it. Returns the tightly packed
/// rows. Blocks the calling thread (never call from the UI thread with a large texture).
pub(crate) fn read_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    region: Region,
    bytes_per_pixel: u32,
) -> Result<Vec<u8>, GpuError> {
    read_texture_level(device, queue, texture, 0, region, bytes_per_pixel)
}

/// [`read_texture`] for one mip level; `region` is given in texels of that level.
pub(crate) fn read_texture_level(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    mip_level: u32,
    region: Region,
    bytes_per_pixel: u32,
) -> Result<Vec<u8>, GpuError> {
    let row = padded_bytes_per_row(region.width, bytes_per_pixel);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("strand readback"),
        size: u64::from(row) * u64::from(region.height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("strand readback encoder"),
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level,
            origin: wgpu::Origin3d {
                x: region.x,
                y: region.y,
                z: 0,
            },
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d {
            width: region.width,
            height: region.height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(Some(encoder.finish()));

    let (sender, receiver) = mpsc::channel();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| GpuError::Readback(e.to_string()))?;
    match receiver.recv() {
        Ok(Ok(())) => {}
        Ok(Err(e)) => return Err(GpuError::Readback(e.to_string())),
        Err(e) => return Err(GpuError::Readback(e.to_string())),
    }
    let tight = (region.width * bytes_per_pixel) as usize;
    let mut out = Vec::with_capacity(tight * region.height as usize);
    {
        let mapped = buffer
            .slice(..)
            .get_mapped_range()
            .map_err(|e| GpuError::Readback(e.to_string()))?;
        for line in mapped.chunks(row as usize) {
            out.extend_from_slice(&line[..tight]);
        }
    }
    buffer.unmap();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_padded_to_the_copy_alignment() {
        assert_eq!(padded_bytes_per_row(1, 4), 256);
        assert_eq!(padded_bytes_per_row(64, 4), 256);
        assert_eq!(padded_bytes_per_row(65, 4), 512);
        assert_eq!(padded_bytes_per_row(100, 8), 1024);
    }

    #[test]
    fn block_on_returns_the_value_of_a_ready_future() {
        assert_eq!(block_on(async { 7 }), 7);
    }
}
