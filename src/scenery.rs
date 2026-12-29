// GPU-only live wallpaper for a window owned by the desktop host.
// One fullscreen triangle, a fixed shader and a tiny per-frame constant buffer.
// The blt model supports layered child windows on the raised desktop.
use windows::{
    Win32::{
        Foundation::{E_FAIL, E_INVALIDARG, HMODULE, HWND},
        Graphics::{
            Direct3D::*,
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
    },
    core::{Error, Result},
};

pub struct Scene {
    swap: IDXGISwapChain,
    context: ID3D11DeviceContext,
    constants: ID3D11Buffer,
    view: ID3D11RenderTargetView,
    dimensions: [f32; 2],
}

pub(crate) fn extent(w: u32, h: u32) -> (u32, u32) {
    // Smooth gradients do not need a full 4K framebuffer. DXGI stretches the
    // scene to the client without resampling any desktop icons or text.
    let scale = (2_073_600. / (w as f64 * h as f64))
        .sqrt()
        .min(3072. / w.max(h) as f64)
        .min(1.);
    let side = |n: u32| ((n as f64 * scale).round() as u32).max(1);
    (side(w), side(h))
}
fn object<T>(o: Option<T>) -> Result<T> {
    o.ok_or_else(|| Error::from_hresult(E_FAIL))
}
pub(crate) const VERTEX: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/vertex.cso"));
const PIXEL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/pixel.cso"));

impl Scene {
    pub fn new(hwnd: HWND, width: u32, height: u32) -> Result<Self> {
        if width == 0 || height == 0 || hwnd.is_invalid() {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        let (w, h) = extent(width, height);
        let desc = DXGI_SWAP_CHAIN_DESC {
            BufferDesc: DXGI_MODE_DESC {
                Width: w,
                Height: h,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                ..Default::default()
            },
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 1,
            OutputWindow: hwnd,
            Windowed: true.into(),
            SwapEffect: DXGI_SWAP_EFFECT_DISCARD,
            ..Default::default()
        };
        let (mut device, mut swap, mut immediate) = (None, None, None);
        unsafe {
            // Do not fall back to software rendering on a desktop that
            // cannot use D3D. The host can keep the system background.
            D3D11CreateDeviceAndSwapChain(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[
                    D3D_FEATURE_LEVEL_11_0,
                    D3D_FEATURE_LEVEL_10_1,
                    D3D_FEATURE_LEVEL_10_0,
                ]),
                D3D11_SDK_VERSION,
                Some(&desc),
                Some(&mut swap),
                Some(&mut device),
                None,
                Some(&mut immediate),
            )?;
            let device = object(device)?;
            let swap = object(swap)?;
            let context = object(immediate)?;
            let buffer: ID3D11Texture2D = swap.GetBuffer(0)?;
            let mut view = None;
            device.CreateRenderTargetView(&buffer, None, Some(&mut view))?;
            let view = object(view)?;
            let mut vs = None;
            let mut ps = None;
            device.CreateVertexShader(VERTEX, None, Some(&mut vs))?;
            device.CreatePixelShader(PIXEL, None, Some(&mut ps))?;
            let mut constants = None;
            device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: 16,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    Usage: D3D11_USAGE_DEFAULT,
                    ..Default::default()
                },
                None,
                Some(&mut constants),
            )?;
            let constants = object(constants)?;
            context.VSSetShader(&object(vs)?, None);
            context.PSSetShader(&object(ps)?, None);
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: w as f32,
                Height: h as f32,
                MaxDepth: 1.,
                ..Default::default()
            }]));
            context.PSSetConstantBuffers(0, Some(&[Some(constants.clone())]));
            Ok(Self {
                swap,
                context,
                constants,
                view,
                dimensions: [w as f32, h as f32],
            })
        }
    }

    fn draw(&self, time: f32, palette: u8, snow: bool) {
        let uniforms = [
            self.dimensions[0],
            self.dimensions[1],
            time,
            // The shader uses half-integer palette boundaries. A quarter-step
            // stores the optional snowfall without changing the chosen colors.
            palette.min(3) as f32 + if snow { 0.25 } else { 0. },
        ];
        unsafe {
            self.context.UpdateSubresource(
                &self.constants,
                0,
                None,
                uniforms.as_ptr().cast(),
                0,
                0,
            );
            self.context
                .OMSetRenderTargets(Some(&[Some(self.view.clone())]), None);
            self.context.Draw(3, 0);
        }
    }
    #[allow(dead_code)]
    pub fn paint(&mut self, time: f32, palette: u8) -> Result<()> {
        self.paint_with_snow(time, palette, palette == 3)
    }

    pub fn paint_with_snow(&mut self, time: f32, palette: u8, snow: bool) -> Result<()> {
        self.draw(time, palette, snow);
        let hr = unsafe { self.swap.Present(0, DXGI_PRESENT_DO_NOT_WAIT) };
        if hr == DXGI_ERROR_WAS_STILL_DRAWING {
            return Ok(());
        }
        hr.ok()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_aspect_and_limits_render_area() {
        assert_eq!(extent(1920, 1080), (1920, 1080));
        assert_eq!(extent(3840, 2160), (1920, 1080));
        assert_eq!(extent(2160, 3840), (1080, 1920));
        for (w, h) in [(3440, 1440), (7680, 2160), (1080, 1920), (1280, 720)] {
            let (x, y) = extent(w, h);
            assert!(x <= w && y <= h && x.max(y) <= 3072);
            assert!((x as f32 / y as f32 - w as f32 / h as f32).abs() < 0.005);
        }
    }
    #[test]
    fn scene_uses_two_distinct_compiled_shaders() {
        assert!(VERTEX.starts_with(b"DXBC") && PIXEL.starts_with(b"DXBC"));
        assert_ne!(VERTEX, PIXEL);
    }
}
