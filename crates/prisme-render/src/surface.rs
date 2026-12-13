use crate::gpu::Gpu;
use windows::Win32::{
    Foundation::HWND,
    Graphics::{
        Direct2D::{Common::*, *},
        DirectComposition::{IDCompositionTarget, IDCompositionVisual},
        Dxgi::{Common::*, *},
    },
};
use windows::core::Result;

/// Surface de dessin transparente attachée à une fenêtre via DirectComposition.
/// Deux tampons seulement ; aucune réallocation tant que la taille ne change pas.
pub struct Surface {
    swapchain: IDXGISwapChain1,
    target_bitmap: Option<ID2D1Bitmap1>,
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
    pub width: u32,
    pub height: u32,
}

impl Surface {
    pub fn new(gpu: &Gpu, hwnd: HWND, width: u32, height: u32) -> Result<Self> {
        let (width, height) = (width.max(1), height.max(1));
        unsafe {
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: width,
                Height: height,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let swapchain = gpu.dxgi_factory.CreateSwapChainForComposition(&gpu.d3d, &desc, None)?;
            let target = gpu.dcomp.CreateTargetForHwnd(hwnd, true)?;
            let visual = gpu.dcomp.CreateVisual()?;
            visual.SetContent(&swapchain)?;
            target.SetRoot(&visual)?;
            gpu.dcomp.Commit()?;
            Ok(Self { swapchain, target_bitmap: None, _target: target, _visual: visual, width, height })
        }
    }

    pub fn resize(&mut self, gpu: &Gpu, width: u32, height: u32) -> Result<()> {
        let (width, height) = (width.max(1), height.max(1));
        if (width, height) == (self.width, self.height) {
            return Ok(());
        }
        self.target_bitmap = None;
        unsafe {
            gpu.dc.SetTarget(None);
            self.swapchain.ResizeBuffers(2, width, height, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SWAP_CHAIN_FLAG(0))?;
        }
        self.width = width;
        self.height = height;
        Ok(())
    }

    /// Prépare le contexte Direct2D partagé pour dessiner dans cette surface.
    pub fn begin(&mut self, gpu: &Gpu) -> Result<()> {
        unsafe {
            if self.target_bitmap.is_none() {
                let surface: IDXGISurface = self.swapchain.GetBuffer(0)?;
                let props = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                    colorContext: std::mem::ManuallyDrop::new(None),
                };
                self.target_bitmap = Some(gpu.dc.CreateBitmapFromDxgiSurface(&surface, Some(&props))?);
            }
            if let Some(b) = self.target_bitmap.as_ref() {
                let img: &ID2D1Image = b;
                gpu.dc.SetTarget(img);
            }
            gpu.dc.BeginDraw();
            gpu.dc.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
        }
        Ok(())
    }

    /// Termine le dessin et présente l'image. Une erreur signale en général la perte du GPU
    /// (pilote mis à jour, mise en veille) : l'appelant recrée alors toutes les ressources.
    pub fn end(&mut self, gpu: &Gpu) -> Result<()> {
        unsafe {
            let r = gpu.dc.EndDraw(None, None);
            // Le tampon arrière change à chaque présentation (modèle « flip ») : la cible
            // Direct2D est recréée à l'image suivante.
            gpu.dc.SetTarget(None);
            self.target_bitmap = None;
            r?;
            self.swapchain.Present(1, DXGI_PRESENT(0)).ok()
        }
    }

    pub fn swapchain(&self) -> &IDXGISwapChain1 {
        &self.swapchain
    }
}

