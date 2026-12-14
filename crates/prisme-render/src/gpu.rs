use std::collections::HashMap;
use windows::Win32::Graphics::{
    Direct2D::{Common::*, *},
    Direct3D::D3D_DRIVER_TYPE_HARDWARE,
    Direct3D::D3D_DRIVER_TYPE_WARP,
    Direct3D11::{D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device},
    DirectComposition::{DCompositionCreateDevice, IDCompositionDevice},
    DirectWrite::{DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory},
    Dxgi::{CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIDevice, IDXGIFactory2},
    Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM},
};
use windows::Win32::Foundation::HMODULE;
use windows::core::{Interface, Result};

/// Ressources GPU partagées par toutes les fenêtres de Prisme (une seule instance par processus).
/// `clone` ne copie que des références COM : c'est toujours le même appareil.
#[derive(Clone)]
pub struct Gpu {
    pub d3d: ID3D11Device,
    pub dxgi_factory: IDXGIFactory2,
    pub d2d_factory: ID2D1Factory1,
    pub dc: ID2D1DeviceContext,
    pub dwrite: IDWriteFactory,
    pub dcomp: IDCompositionDevice,
    /// `true` si le rendu passe par le processeur (pas de GPU compatible) : on réduit alors les effets.
    pub software: bool,
}

impl Gpu {
    pub fn new() -> Result<Self> {
        unsafe {
            let mut d3d: Option<ID3D11Device> = None;
            let mut software = false;
            let hw = D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d3d), None, None);
            if hw.is_err() {
                software = true;
                D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d3d), None, None)?;
            }
            let d3d = d3d.ok_or_else(windows::core::Error::empty)?;
            let dxgi: IDXGIDevice = d3d.cast()?;
            let d2d_factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, Some(&D2D1_FACTORY_OPTIONS::default()))?;
            let device = d2d_factory.CreateDevice(&dxgi)?;
            let dc = device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            dc.SetUnitMode(D2D1_UNIT_MODE_PIXELS);
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let dxgi_factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            Ok(Self { d3d, dxgi_factory, d2d_factory, dc, dwrite, dcomp, software })
        }
    }

    /// Crée une texture GPU à partir de pixels BGRA prémultipliés.
    pub fn bitmap(&self, width: u32, height: u32, pixels: &[u8]) -> Result<ID2D1Bitmap1> {
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            colorContext: std::mem::ManuallyDrop::new(None),
        };
        unsafe { self.dc.CreateBitmap(D2D_SIZE_U { width, height }, Some(pixels.as_ptr() as *const _), width * 4, &props) }
    }
}

/// Cache de textures d'icônes, borné : au-delà de `capacity`, les icônes les moins
/// récemment utilisées sont libérées (mémoire GPU et RAM).
pub struct IconCache {
    map: HashMap<String, (ID2D1Bitmap1, u64)>,
    failed: std::collections::HashSet<String>,
    clock: u64,
    capacity: usize,
}

impl IconCache {
    pub fn new(capacity: usize) -> Self {
        Self { map: HashMap::new(), failed: Default::default(), clock: 0, capacity }
    }

    pub fn get(&mut self, key: &str) -> Option<ID2D1Bitmap1> {
        self.clock += 1;
        let c = self.clock;
        self.map.get_mut(key).map(|(b, t)| {
            *t = c;
            b.clone()
        })
    }

    pub fn contains(&self, key: &str) -> bool {
        self.map.contains_key(key)
    }

    pub fn insert(&mut self, key: String, bmp: ID2D1Bitmap1) {
        self.clock += 1;
        self.map.insert(key, (bmp, self.clock));
        while self.map.len() > self.capacity {
            let oldest = self.map.iter().min_by_key(|(_, (_, t))| *t).map(|(k, _)| k.clone());
            match oldest {
                Some(k) => {
                    self.map.remove(&k);
                }
                None => break,
            }
        }
    }

    /// Libère tout (changement de taille d'icône, perte du périphérique GPU).
    pub fn clear(&mut self) {
        self.map.clear();
        self.failed.clear();
    }

    pub fn failed(&self, key: &str) -> bool {
        self.failed.contains(key)
    }

    pub fn mark_failed(&mut self, key: String) {
        if self.failed.len() > 512 {
            self.failed.clear();
        }
        self.failed.insert(key);
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}
