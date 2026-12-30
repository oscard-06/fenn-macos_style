//! A click-through window that pictures are drawn on by the graphics card.

use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, PCSTR, Result, s, w};

use crate::genie::Area;
use crate::pixels::Pixels;

/// Two for each row; rows are 4 pixels apart, so enough for a window 4000 pixels high.
const MAX_VERTICES: usize = 2048;
const SHADER: &str = include_str!("surface.hlsl");

/// Laid out as `Frame` in the shader.
#[repr(C)]
#[derive(Clone, Copy)]
struct Constants {
    screen: [f32; 2],
    size: [f32; 2],
    radius: f32,
    strength: f32,
    opaque: f32,
    fine: f32,
}

/// A corner of a mesh: where it goes in screen pixels, and which part of the picture is there.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Vertex {
    pub at: [f32; 2],
    pub uv: [f32; 2],
}

/// A window's picture on the graphics card.
#[derive(Clone)]
pub struct Picture {
    view: ID3D11ShaderResourceView,
    size: [f32; 2],
}

impl Picture {
    /// In its own pixels.
    pub fn width(&self) -> f32 {
        self.size[0]
    }

    /// Whether it was taken at the size the window has now.
    pub fn fits(&self, window: Area) -> bool {
        self.size == [window.right - window.left, window.bottom - window.top]
    }
}

/// A picture to be drawn, stretched over a strip of triangles.
pub struct Sprite<'a> {
    pub picture: &'a Picture,
    pub mesh: Vec<Vertex>,
    /// Radius of the picture's corners, in its own pixels.
    pub radius: f32,
    /// From 0, invisible, to 1.
    pub strength: f32,
    /// For pictures whose transparency means nothing, as in copies of windows. All others
    /// have their colours multiplied by it.
    pub opaque: bool,
    /// Averages the picture with care where it is shrunk: for small things, as it takes time.
    pub fine: bool,
}

/// The window, and everything needed to draw on it.
pub struct Surface {
    hwnd: HWND,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    swap_chain: IDXGISwapChain1,
    composition: IDCompositionDevice,
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
    vertices: ID3D11Buffer,
    constants: ID3D11Buffer,
    /// Where it is: left, top, width, height.
    area: [i32; 4],
    shown: bool,
}

/// The surface takes no part in anything, so Windows' default answers do.
unsafe extern "system" fn window_proc(h: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, message, w, l) }
}

fn compile(entry: PCSTR, target: PCSTR) -> Result<ID3DBlob> {
    let mut code = None;
    unsafe {
        D3DCompile(
            SHADER.as_ptr() as *const c_void,
            SHADER.len(),
            None,
            None,
            None,
            entry,
            target,
            0,
            0,
            &mut code,
            None,
        )?;
    }
    code.ok_or_else(|| E_FAIL.into())
}

fn bytes(blob: &ID3DBlob) -> &[u8] {
    unsafe { std::slice::from_raw_parts(blob.GetBufferPointer() as *const u8, blob.GetBufferSize()) }
}

/// A buffer that is written afresh for every draw.
fn dynamic_buffer(device: &ID3D11Device, size: usize, bind: D3D11_BIND_FLAG) -> Result<ID3D11Buffer> {
    let description = D3D11_BUFFER_DESC {
        ByteWidth: size as u32,
        Usage: D3D11_USAGE_DYNAMIC,
        BindFlags: bind.0 as u32,
        CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
        ..Default::default()
    };
    let mut out = None;
    unsafe { device.CreateBuffer(&description, None, Some(&mut out))? };
    out.ok_or_else(|| E_FAIL.into())
}

/// Sets everything about drawing that stays the same for the life of the program.
fn set_pipeline(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    vertices: &ID3D11Buffer,
    constants: &ID3D11Buffer,
) -> Result<()> {
    unsafe {
        let (vs, ps) = (compile(s!("vs"), s!("vs_5_0"))?, compile(s!("ps"), s!("ps_5_0"))?);
        let (mut vertex, mut pixel, mut layout, mut sampler, mut blend) = (None, None, None, None, None);
        device.CreateVertexShader(bytes(&vs), None, Some(&mut vertex))?;
        device.CreatePixelShader(bytes(&ps), None, Some(&mut pixel))?;
        let element = |name, offset| D3D11_INPUT_ELEMENT_DESC {
            SemanticName: name,
            Format: DXGI_FORMAT_R32G32_FLOAT,
            AlignedByteOffset: offset,
            InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
            ..Default::default()
        };
        device.CreateInputLayout(
            &[element(s!("POSITION"), 0), element(s!("TEXCOORD"), 8)],
            bytes(&vs),
            Some(&mut layout),
        )?;
        // The window is squeezed far more across than down.
        device.CreateSamplerState(
            &D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_ANISOTROPIC,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MaxAnisotropy: 16,
                MaxLOD: f32::MAX,
                ..Default::default()
            },
            Some(&mut sampler),
        )?;
        let mut over = D3D11_BLEND_DESC::default();
        over.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: true.into(),
            SrcBlend: D3D11_BLEND_ONE,
            DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOp: D3D11_BLEND_OP_ADD,
            SrcBlendAlpha: D3D11_BLEND_ONE,
            DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOpAlpha: D3D11_BLEND_OP_ADD,
            RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
        };
        device.CreateBlendState(&over, Some(&mut blend))?;
        context.IASetInputLayout(layout.as_ref());
        context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
        context.IASetVertexBuffers(0, 1, Some(&Some(vertices.clone())), Some(&(size_of::<Vertex>() as u32)), Some(&0));
        context.VSSetShader(vertex.as_ref(), None);
        context.PSSetShader(pixel.as_ref(), None);
        context.VSSetConstantBuffers(0, Some(&[Some(constants.clone())]));
        context.PSSetConstantBuffers(0, Some(&[Some(constants.clone())]));
        context.PSSetSamplers(0, Some(&[sampler]));
        context.OMSetBlendState(blend.as_ref(), None, u32::MAX);
    }
    Ok(())
}

impl Surface {
    /// Makes one covering `area` (left, top, width, height), hidden to begin with.
    pub fn new(area: [i32; 4]) -> Result<Surface> {
        unsafe {
            let class = w!("MacosStyleSurface");
            let instance = GetModuleHandleW(None)?.into();
            // Fails harmlessly for the second surface: the first has registered it.
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance,
                lpszClassName: class,
                ..Default::default()
            });
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE,
                class,
                w!("macOS Style"),
                WS_POPUP,
                area[0],
                area[1],
                area[2],
                area[3],
                None,
                None,
                Some(instance),
                None,
            )?;

            let (mut device, mut context) = (None, None);
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let (device, context) = (device.ok_or(E_FAIL)?, context.ok_or(E_FAIL)?);
            let dxgi: IDXGIDevice1 = device.cast()?;
            // One frame in flight: the picture must not trail the window it replaces.
            dxgi.SetMaximumFrameLatency(1)?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let swap_chain = factory.CreateSwapChainForComposition(
                &device,
                &DXGI_SWAP_CHAIN_DESC1 {
                    Width: area[2] as u32,
                    Height: area[3] as u32,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 2,
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                    AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                    ..Default::default()
                },
                None,
            )?;
            let composition: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let target = composition.CreateTargetForHwnd(hwnd, true)?;
            let visual = composition.CreateVisual()?;
            visual.SetContent(&swap_chain)?;
            target.SetRoot(&visual)?;
            composition.Commit()?;

            let vertices = dynamic_buffer(&device, MAX_VERTICES * size_of::<Vertex>(), D3D11_BIND_VERTEX_BUFFER)?;
            let constants = dynamic_buffer(&device, size_of::<Constants>(), D3D11_BIND_CONSTANT_BUFFER)?;

            set_pipeline(&device, &context, &vertices, &constants)?;

            Ok(Surface {
                hwnd,
                device,
                context,
                swap_chain,
                composition,
                _target: target,
                _visual: visual,
                vertices,
                constants,
                area,
                shown: false,
            })
        }
    }

    /// Puts a picture on the graphics card.
    pub fn picture(&self, pixels: &Pixels) -> Result<Picture> {
        let &Pixels { ref bgra, width, height } = pixels;
        unsafe {
            let (mut texture, mut view) = (None, None);
            self.device.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: width,
                    Height: height,
                    MipLevels: 0,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    BindFlags: (D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET).0 as u32,
                    MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut texture),
            )?;
            let texture = texture.ok_or(E_FAIL)?;
            self.context.UpdateSubresource(&texture, 0, None, bgra.as_ptr() as *const c_void, width * 4, 0);
            self.device.CreateShaderResourceView(&texture, None, Some(&mut view))?;
            let view = view.ok_or(E_FAIL)?;
            self.context.GenerateMips(&view);
            Ok(Picture { view, size: [width as f32, height as f32] })
        }
    }

    /// Moves it to cover `area`.
    pub fn resize(&mut self, area: [i32; 4]) -> Result<()> {
        if area == self.area {
            return Ok(());
        }
        unsafe {
            self.context.OMSetRenderTargets(None, None);
            let keep = DXGI_SWAP_CHAIN_FLAG(0);
            self.swap_chain.ResizeBuffers(0, area[2] as u32, area[3] as u32, DXGI_FORMAT_UNKNOWN, keep)?;
        }
        self.area = area;
        Ok(())
    }

    /// Brings it up just below the window `under`, or on top of everything for HWND_TOPMOST.
    pub fn show(&mut self, under: HWND) -> Result<()> {
        if !self.shown {
            self.shown = true;
            let [x, y, width, height] = self.area;
            unsafe { SetWindowPos(self.hwnd, Some(under), x, y, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW)? };
        }
        Ok(())
    }

    pub fn shown(&self) -> bool {
        self.shown
    }

    /// A visible surface costs the desktop a little even when it is empty.
    pub fn hide(&mut self) {
        if self.shown {
            self.shown = false;
            // Leaves an empty frame behind, or the last one would flash up next time.
            let _ = self.draw(&[]);
            unsafe {
                let _ = DwmFlush();
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }

    /// Brings it back up if `window` has come to lie above it.
    pub fn keep_above(&self, window: HWND) {
        unsafe {
            let mut above = GetWindow(self.hwnd, GW_HWNDPREV);
            while let Ok(h) = above {
                if h == window {
                    let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
                    let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
                    return;
                }
                above = GetWindow(h, GW_HWNDPREV);
            }
        }
    }

    /// Keeps it out of screenshots and recordings, ours included.
    pub fn exclude_from_capture(&self) -> Result<()> {
        unsafe { SetWindowDisplayAffinity(self.hwnd, WDA_EXCLUDEFROMCAPTURE) }
    }

    /// Fills a buffer made by `dynamic_buffer`.
    fn write<T: Copy>(&self, buffer: &ID3D11Buffer, data: &[T]) -> Result<()> {
        unsafe {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context.Map(buffer, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))?;
            std::ptr::copy_nonoverlapping(data.as_ptr(), mapped.pData as *mut T, data.len());
            self.context.Unmap(buffer, 0);
            Ok(())
        }
    }

    /// Draws `sprites`, the first at the bottom, and waits for its turn on screen.
    pub fn draw(&self, sprites: &[Sprite]) -> Result<()> {
        unsafe {
            let [x, y, width, height] = self.area.map(|v| v as f32);
            let back: ID3D11Texture2D = self.swap_chain.GetBuffer(0)?;
            let mut view = None;
            self.device.CreateRenderTargetView(&back, None, Some(&mut view))?;
            let view = view.ok_or(E_FAIL)?;
            self.context.OMSetRenderTargets(Some(&[Some(view.clone())]), None);
            self.context.ClearRenderTargetView(&view, &[0.0; 4]);
            self.context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: width,
                Height: height,
                MaxDepth: 1.0,
                ..Default::default()
            }]));
            for sprite in sprites {
                let mesh: Vec<Vertex> = sprite
                    .mesh
                    .iter()
                    .take(MAX_VERTICES)
                    .map(|v| Vertex { at: [v.at[0] - x, v.at[1] - y], uv: v.uv })
                    .collect();
                self.write(&self.vertices, &mesh)?;
                self.write(
                    &self.constants,
                    &[Constants {
                        screen: [width, height],
                        size: sprite.picture.size,
                        radius: sprite.radius,
                        strength: sprite.strength,
                        opaque: if sprite.opaque { 1.0 } else { 0.0 },
                        fine: if sprite.fine { 1.0 } else { 0.0 },
                    }],
                )?;
                self.context.PSSetShaderResources(0, Some(&[Some(sprite.picture.view.clone())]));
                self.context.Draw(mesh.len() as u32, 0);
            }
            self.swap_chain.Present(1, DXGI_PRESENT(0)).ok()?;
            self.composition.Commit()
        }
    }
}
