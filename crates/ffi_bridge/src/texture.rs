//! Zero-copy GPU texture surface registry for decoded video frames.
//!
//! Per ADR-004 and ADR-007, decoded frames are never copied across the Dart
//! FFI bridge. Native decoders render into a platform GPU texture registered
//! with Flutter's `TextureRegistry`, and Dart only composes `Texture(textureId)`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};

/// Native GPU texture sharing backend backing a Flutter `TextureId`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextureBackend {
    /// Windows Direct3D 11 shared texture.
    D3d11,
    /// Linux DMABUF / OpenGL external texture.
    DmabufGl,
    /// macOS / iOS `CVPixelBuffer` backed by Metal.
    MetalCvPixelBuffer,
    /// Android `SurfaceTexture` backed by `MediaCodec`.
    AndroidSurfaceTexture,
}

/// Metadata describing a registered zero-copy video surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpuTextureDescriptor {
    /// Flutter `TextureRegistry` identifier.
    pub texture_id: i64,
    /// Platform GPU backend.
    pub backend: TextureBackend,
    /// Current surface width in pixels.
    pub width: u32,
    /// Current surface height in pixels.
    pub height: u32,
    /// Monotonic frame sequence counter (incremented on GPU present).
    pub frame_sequence: u64,
}

/// Thread-safe registry of active zero-copy GPU texture surfaces.
pub struct TextureSurfaceRegistry {
    next_id: AtomicI64,
    surfaces: Mutex<HashMap<i64, GpuTextureDescriptor>>,
}

impl Default for TextureSurfaceRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl TextureSurfaceRegistry {
    /// Creates an empty texture registry.
    #[must_use]
    pub fn new() -> Self {
        Self {
            next_id: AtomicI64::new(1),
            surfaces: Mutex::new(HashMap::new()),
        }
    }

    /// Registers a new zero-copy GPU texture surface and returns its descriptor.
    #[must_use]
    pub fn register(
        &self,
        backend: TextureBackend,
        width: u32,
        height: u32,
    ) -> GpuTextureDescriptor {
        let texture_id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let descriptor = GpuTextureDescriptor {
            texture_id,
            backend,
            width,
            height,
            frame_sequence: 0,
        };
        self.lock().insert(texture_id, descriptor);
        descriptor
    }

    /// Records a newly presented frame on an existing GPU surface without copying
    /// pixel data into Rust/Dart heap memory.
    #[must_use]
    pub fn mark_frame_available(
        &self,
        texture_id: i64,
        width: u32,
        height: u32,
    ) -> Option<GpuTextureDescriptor> {
        let mut guard = self.lock();
        let entry = guard.get_mut(&texture_id)?;
        entry.width = width;
        entry.height = height;
        entry.frame_sequence = entry.frame_sequence.saturating_add(1);
        Some(*entry)
    }

    /// Unregisters and releases a texture surface descriptor.
    pub fn unregister(&self, texture_id: i64) -> Option<GpuTextureDescriptor> {
        self.lock().remove(&texture_id)
    }

    /// Looks up a registered texture surface by id.
    #[must_use]
    pub fn get(&self, texture_id: i64) -> Option<GpuTextureDescriptor> {
        self.lock().get(&texture_id).copied()
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<i64, GpuTextureDescriptor>> {
        self.surfaces.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Returns the default zero-copy GPU texture backend for the current target OS.
#[must_use]
pub const fn default_texture_backend() -> TextureBackend {
    #[cfg(target_os = "windows")]
    {
        TextureBackend::D3d11
    }
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        TextureBackend::MetalCvPixelBuffer
    }
    #[cfg(target_os = "android")]
    {
        TextureBackend::AndroidSurfaceTexture
    }
    #[cfg(not(any(
        target_os = "windows",
        target_os = "macos",
        target_os = "ios",
        target_os = "android"
    )))]
    {
        TextureBackend::DmabufGl
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn registers_updates_and_unregisters_zero_copy_surface() {
        let registry = TextureSurfaceRegistry::new();
        let desc = registry.register(TextureBackend::D3d11, 1920, 1080);
        assert_eq!(desc.texture_id, 1);
        assert_eq!(desc.frame_sequence, 0);

        let updated = registry
            .mark_frame_available(desc.texture_id, 2560, 1440)
            .unwrap();
        assert_eq!(updated.width, 2560);
        assert_eq!(updated.height, 1440);
        assert_eq!(updated.frame_sequence, 1);

        assert!(registry.unregister(desc.texture_id).is_some());
        assert!(registry.get(desc.texture_id).is_none());
    }
}
