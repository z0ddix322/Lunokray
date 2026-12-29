//! Transparent snowfall over a photo or the host's nested MFPlay view.
//! The visual lives in the wallpaper's own top composition layer. It has
//! no HWND, no independent desktop z-order and no input or focus surface.
use crate::{scenery, shell};
use windows::{
    Win32::{
        Foundation::{E_FAIL, E_INVALIDARG, HMODULE, HWND, RECT},
        Graphics::{
            Direct3D::*,
            Direct3D11::*,
            DirectComposition::*,
            Dxgi::{Common::*, *},
        },
        UI::WindowsAndMessaging::*,
    },
    core::{Error, Interface, Result},
};
use windows_numerics::Matrix3x2;

pub struct Snow {
    target: IDCompositionTarget,
    compositor: IDCompositionDevice,
    swap: IDXGISwapChain1,
    context: ID3D11DeviceContext,
    constants: ID3D11Buffer,
    view: ID3D11RenderTargetView,
    dimensions: [f32; 2],
    presented: Option<f32>,
}

const SNOW_PIXEL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/snow_pixel.cso"));

fn required<T>(value: Option<T>) -> Result<T> {
    value.ok_or_else(|| Error::from_hresult(E_FAIL))
}

impl Snow {
    pub fn new(parent: HWND, width: u32, height: u32) -> Result<Self> {
        if width == 0
            || height == 0
            || parent.is_invalid()
            || shell::pid(parent) != std::process::id()
            || shell::class(parent) != "Orbita.Wallpaper.Surface.1"
        {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        let mut area = RECT::default();
        let flags = WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
        unsafe {
            GetClientRect(parent, &mut area)?;
            if GetWindowLongW(parent, GWL_STYLE) as u32 & WS_CHILD.0 == 0
                || GetWindowLongW(parent, GWL_EXSTYLE) as u32 & flags.0 != flags.0
                || (area.right as u32, area.bottom as u32) != (width, height)
            {
                return Err(Error::from_hresult(E_INVALIDARG));
            }
        }

        let (w, h) = scenery::extent(width, height);
        let (mut device, mut context) = (None, None);
        unsafe {
            D3D11CreateDevice(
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
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let device = required(device)?;
            let context = required(context)?;
            let dxgi: IDXGIDevice = device.cast()?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w,
                Height: h,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let swap = factory.CreateSwapChainForComposition(&device, &desc, None)?;
            let buffer: ID3D11Texture2D = swap.GetBuffer(0)?;
            let (mut view, mut vs, mut ps, mut constants) = (None, None, None, None);
            device.CreateRenderTargetView(&buffer, None, Some(&mut view))?;
            device.CreateVertexShader(scenery::VERTEX, None, Some(&mut vs))?;
            device.CreatePixelShader(SNOW_PIXEL, None, Some(&mut ps))?;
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
            let constants = required(constants)?;
            context.VSSetShader(&required(vs)?, None);
            context.PSSetShader(&required(ps)?, None);
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: w as f32,
                Height: h as f32,
                MaxDepth: 1.,
                ..Default::default()
            }]));
            context.PSSetConstantBuffers(0, Some(&[Some(constants.clone())]));

            // true selects the layer above this host's children. It does
            // not change the Z-order of this host or any other window.
            let compositor: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let target = compositor.CreateTargetForHwnd(parent, true)?;
            let visual = compositor.CreateVisual()?;
            visual.SetContent(&swap)?;
            if (w, h) != (width, height) {
                visual.SetTransform2(&Matrix3x2 {
                    M11: width as f32 / w as f32,
                    M22: height as f32 / h as f32,
                    ..Default::default()
                })?;
            }
            target.SetRoot(&visual)?;
            // Commit only after the first complete, premultiplied frame.
            Ok(Self {
                target,
                compositor,
                swap,
                context,
                constants,
                view: required(view)?,
                dimensions: [w as f32, h as f32],
                presented: None,
            })
        }
    }

    pub fn paint(&mut self, time: f32) -> Result<()> {
        if !time.is_finite() {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        // DWM retains the visual across video and photo repaints. Do not
        // submit a second frame while paused or during the initial show.
        if self.presented == Some(time) {
            return Ok(());
        }
        let uniforms = [self.dimensions[0], self.dimensions[1], time, 0.];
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
            let flags = if self.presented.is_some() {
                DXGI_PRESENT_DO_NOT_WAIT
            } else {
                DXGI_PRESENT(0)
            };
            let hr = self.swap.Present(0, flags);
            if hr == DXGI_ERROR_WAS_STILL_DRAWING && self.presented.is_some() {
                return Ok(());
            }
            hr.ok()?;
            if self.presented.is_none() {
                self.compositor.Commit()?;
            }
            self.presented = Some(time);
        }
        Ok(())
    }
}

impl Drop for Snow {
    fn drop(&mut self) {
        if self.presented.is_some() {
            unsafe {
                let _ = self.target.SetRoot(None::<&IDCompositionVisual>);
                let _ = self.compositor.Commit();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_overlay_uses_a_compiled_shader() {
        assert!(SNOW_PIXEL.starts_with(b"DXBC"));
        assert_ne!(SNOW_PIXEL, scenery::VERTEX);
    }

    #[test]
    fn missing_host_rejected_before_rendering() {
        assert!(Snow::new(HWND::default(), 640, 360).is_err());
    }
}
