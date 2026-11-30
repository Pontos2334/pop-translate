mod raster;

use super::Globals;
use anyhow::{Context, Result, ensure};
use collections::FxHashMap;
use gpui::{
    AtlasBackend, AtlasKey, AtlasState, AtlasTextureId, AtlasTextureKind, AtlasTile, Bounds,
    DevicePixels, PlatformAtlas, Scene, Size, TileId, point,
};
use memmap2::{MmapMut, MmapOptions};
use parking_lot::Mutex;
use std::{
    borrow::Cow,
    os::fd::AsFd,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use wayland_client::{
    Proxy,
    protocol::{wl_buffer, wl_shm, wl_surface},
};

pub(super) struct SoftwareRenderer {
    pub atlas: Arc<SoftwareAtlas>,
    size: Size<DevicePixels>,
    buffers: Vec<Buffer>,
    rasterizer: raster::Rasterizer,
}

impl SoftwareRenderer {
    pub const MAX_DIMENSION: u32 = 8192;

    pub fn new(size: Size<DevicePixels>) -> Self {
        Self {
            atlas: Arc::new(SoftwareAtlas::default()),
            size,
            buffers: Vec::new(),
            rasterizer: raster::Rasterizer::default(),
        }
    }

    pub fn resize(&mut self, size: Size<DevicePixels>) {
        if self.size != size {
            self.size = size;
            self.buffers.clear();
        }
    }

    pub fn draw(
        &mut self,
        scene: &Scene,
        surface: &wl_surface::WlSurface,
        globals: &Globals,
    ) -> bool {
        let mut available = self.buffers.iter().position(|buffer| !buffer.is_busy());
        if available.is_none() && self.buffers.len() < 2 {
            match Buffer::new(self.size, globals) {
                Ok(buffer) => {
                    available = Some(self.buffers.len());
                    self.buffers.push(buffer);
                }
                Err(err) => log::error!("Unable to allocate Wayland frame buffer: {err:#}"),
            }
        }
        let Some(buffer) = available.map(|index| &mut self.buffers[index]) else {
            return false;
        };
        self.rasterizer.draw(
            &mut buffer.data,
            buffer.width,
            buffer.height,
            scene,
            &self.atlas.0.lock().backend,
        );
        buffer.busy().store(true, Ordering::Relaxed);
        surface.attach(Some(&buffer.proxy), 0, 0);
        if surface.version() >= 4 {
            surface.damage_buffer(0, 0, buffer.width as i32, buffer.height as i32);
        } else {
            surface.damage(0, 0, i32::MAX, i32::MAX);
        }
        surface.commit();
        true
    }
}

struct Buffer {
    proxy: wl_buffer::WlBuffer,
    data: MmapMut,
    width: u32,
    height: u32,
}

impl Buffer {
    fn new(size: Size<DevicePixels>, globals: &Globals) -> Result<Self> {
        let clamp = |value: DevicePixels| value.0.clamp(1, SoftwareRenderer::MAX_DIMENSION as i32);
        let width = clamp(size.width);
        let height = clamp(size.height);
        let stride = width * 4;
        let bytes = stride * height;
        let file = tempfile::tempfile().context("create shared memory file")?;
        file.set_len(bytes as u64)?;
        // The client is the sole writer, and only writes between wl_buffer.release and attach.
        let data = unsafe { MmapOptions::new().map_mut(&file)? };
        let pool = globals
            .shm
            .create_pool(file.as_fd(), bytes, &globals.qh, ());
        let proxy = pool.create_buffer(
            0,
            width,
            height,
            stride,
            wl_shm::Format::Argb8888,
            &globals.qh,
            AtomicBool::new(false),
        );
        pool.destroy();
        Ok(Self {
            proxy,
            data,
            width: width as u32,
            height: height as u32,
        })
    }

    fn busy(&self) -> &AtomicBool {
        self.proxy
            .data::<AtomicBool>()
            .expect("buffer has a release flag")
    }

    fn is_busy(&self) -> bool {
        self.busy().load(Ordering::Relaxed)
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        self.proxy.destroy();
    }
}

#[derive(Default)]
pub(super) struct SoftwareAtlas(Mutex<AtlasState<BitmapStore>>);

impl PlatformAtlas for SoftwareAtlas {
    fn get_or_insert_with<'a>(
        &self,
        key: AtlasKey,
        build: &mut dyn FnMut() -> Result<Option<(Size<DevicePixels>, Cow<'a, [u8]>)>>,
    ) -> Result<Option<AtlasTile>> {
        self.0.lock().get_or_insert_with(key, build)
    }

    fn remove(&self, key: &AtlasKey) {
        self.0.lock().remove(key);
    }
}

#[derive(Default)]
struct BitmapStore {
    next_id: u32,
    pixels: FxHashMap<u32, Box<[u8]>>,
}

impl AtlasBackend for BitmapStore {
    fn insert(
        &mut self,
        kind: AtlasTextureKind,
        size: Size<DevicePixels>,
        bytes: &[u8],
    ) -> Result<AtlasTile> {
        let pixel_size = if kind == AtlasTextureKind::Monochrome {
            1
        } else {
            4
        };
        ensure!(size.width.0 > 0 && size.height.0 > 0, "empty sprite");
        let expected = (size.width.0 as usize)
            .checked_mul(size.height.0 as usize)
            .and_then(|pixels| pixels.checked_mul(pixel_size));
        ensure!(expected == Some(bytes.len()), "invalid sprite byte count");
        let id = self.next_id;
        self.next_id = id.checked_add(1).context("sprite atlas IDs exhausted")?;
        self.pixels.insert(id, bytes.into());
        Ok(AtlasTile {
            texture_id: AtlasTextureId { index: 0, kind },
            tile_id: TileId(id),
            padding: 0,
            bounds: Bounds {
                origin: point(DevicePixels(0), DevicePixels(0)),
                size,
            },
        })
    }

    fn remove(&mut self, tile: AtlasTile) {
        self.pixels.remove(&tile.tile_id.0);
    }
}
