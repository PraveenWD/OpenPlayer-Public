//! DirectComposition puts a transparent, event-driven Direct2D layer above
//! The decoder's native child HWND. Video frames never travel through our UI buffers.
use std::{cell::RefCell, collections::HashMap};
use windows::{
    Win32::{
        Foundation::{HMODULE, HWND},
        Graphics::{
            Direct2D::{Common::*, *},
            Direct3D::*,
            Direct3D11::*,
            DirectComposition::*,
            DirectWrite::*,
            Dxgi::{Common::*, *},
        },
    },
    core::{Interface, Result, w},
};
use windows_numerics::{Matrix3x2, Vector2};

pub type Rect = D2D_RECT_F;
pub type Bitmap = ID2D1Bitmap1;
type Color = D2D1_COLOR_F;

pub fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        left: x,
        top: y,
        right: x + width,
        bottom: y + height,
    }
}

pub fn rgba(rgb: u32, a: f32) -> Color {
    Color {
        r: ((rgb >> 16) & 255) as f32 / 255.,
        g: ((rgb >> 8) & 255) as f32 / 255.,
        b: (rgb & 255) as f32 / 255.,
        a,
    }
}

pub fn rgb(value: u32) -> Color {
    rgba(value, 1.)
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
pub enum Face {
    Normal,
    Bold,
    Display,
    Body,
    Icon,
}

pub struct Canvas {
    composition: IDCompositionDevice,
    visual: IDCompositionVisual,
    fade: IDCompositionEffectGroup,
    panel_visible: bool,
    _target: IDCompositionTarget,
    swap: IDXGISwapChain2,
    context: ID2D1DeviceContext,
    write: IDWriteFactory,
    brush: ID2D1SolidColorBrush,
    play_icon: ID2D1PathGeometry1,
    formats: RefCell<HashMap<(Face, u16, bool), IDWriteTextFormat>>,
    pub width: f32,
    pub height: f32,
    pub scale: f32,
    pub backdrop: Bitmap,
    dimensions: (u32, u32),
}

fn make_device() -> Result<ID3D11Device> {
    let mut device = None;
    for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
        // SAFETY: no custom adapter, output pointer lives throughout the call.
        let result = unsafe {
            D3D11CreateDevice(
                None,
                driver,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )
        };
        if let Some(device) = device {
            return Ok(device);
        }
        if driver == D3D_DRIVER_TYPE_WARP {
            result?;
        }
    }
    Err(windows::core::Error::from(
        windows::Win32::Foundation::E_FAIL,
    ))
}

fn properties() -> D2D1_BITMAP_PROPERTIES1 {
    D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.,
        dpiY: 96.,
        ..Default::default()
    }
}

pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

impl Pixels {
    fn upload(&self, context: &ID2D1DeviceContext) -> Result<Bitmap> {
        let size = D2D_SIZE_U {
            width: self.width,
            height: self.height,
        };
        if self.bgra.len() != self.width as usize * self.height as usize * 4 {
            return Err(windows::core::Error::from(
                windows::Win32::Foundation::E_INVALIDARG,
            ));
        }
        // SAFETY: CreateBitmap copies the checked, tightly packed BGRA data.
        unsafe {
            context.CreateBitmap(
                size,
                Some(self.bgra.as_ptr().cast()),
                self.width * 4,
                &properties(),
            )
        }
    }
}

impl Canvas {
    pub fn new(hwnd: isize, width: u32, height: u32) -> Result<Self> {
        let device = make_device()?;
        let dxgi: IDXGIDevice = device.cast()?;
        // SAFETY: the event-loop thread owns every COM object and the live HWND.
        unsafe {
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let swap: IDXGISwapChain2 = factory
                .CreateSwapChainForComposition(
                    &device,
                    &DXGI_SWAP_CHAIN_DESC1 {
                        Width: 1,
                        Height: 1,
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
                    },
                    None,
                )?
                .cast()?;
            let composition: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let target = composition.CreateTargetForHwnd(HWND(hwnd as _), true)?;
            let visual = composition.CreateVisual()?;
            visual.SetContent(&swap)?;
            let fade = composition.CreateEffectGroup()?;
            fade.SetOpacity2(1.)?;
            visual.SetEffect(&fade)?;
            target.SetRoot(&visual)?;
            composition.Commit()?;

            let factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            // Cache a gently rounded triangle for every play control, including the launcher mark.
            let play_icon = factory.CreatePathGeometry()?;
            let path = play_icon.Open()?;
            let at = |x, y| Vector2 { X: x, Y: y };
            path.BeginFigure(at(-7., -8.), D2D1_FIGURE_BEGIN_FILLED);
            path.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                point1: at(-7., -11.4),
                point2: at(-4., -9.6),
            });
            path.AddLine(at(9.4, -1.65));
            path.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                point1: at(12.3, 0.),
                point2: at(9.4, 1.65),
            });
            path.AddLine(at(-4., 9.6));
            path.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                point1: at(-7., 11.4),
                point2: at(-7., 8.),
            });
            path.EndFigure(D2D1_FIGURE_END_CLOSED);
            path.Close()?;
            let context = factory
                .CreateDevice(&dxgi)?
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            context.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = context.CreateSolidColorBrush(&rgb(0xffffff), None)?;
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            // Empty-state and missing-art fallbacks stay OLED black. No bundled
            // scenic image is used as a placeholder or a title poster.
            let backdrop = Pixels {
                width: 1,
                height: 1,
                bgra: vec![0, 0, 0, 255],
            }
            .upload(&context)?;
            let mut canvas = Self {
                composition,
                visual,
                fade,
                panel_visible: true,
                _target: target,
                swap,
                context,
                write,
                brush,
                play_icon,
                formats: RefCell::new(HashMap::new()),
                width: 0.,
                height: 0.,
                scale: 1.,
                backdrop,
                dimensions: (0, 0),
            };
            canvas.resize(width, height)?;
            Ok(canvas)
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        if width == 0 || height == 0 || self.dimensions == (width, height) {
            return Ok(());
        }
        let (w, h) = (width as f32, height as f32);
        self.scale = (w / 1280.).min(h / 720.);
        self.width = w / self.scale;
        self.height = h / self.scale;
        // Bound only the UI allocation on high-DPI displays. The video child
        // always receives the full physical client rectangle.
        let factor = (1920. / w).min(1080. / h).min(1.);
        let (bw, bh) = ((w * factor).ceil() as u32, (h * factor).ceil() as u32);
        unsafe {
            self.context.SetTarget(None);
            self.swap
                .ResizeBuffers(2, bw, bh, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
            self.swap.SetMatrixTransform(&DXGI_MATRIX_3X2_F {
                _11: w / bw as f32,
                _22: h / bh as f32,
                ..Default::default()
            })?;
            let surface: IDXGISurface = self.swap.GetBuffer(0)?;
            let mut options = properties();
            options.bitmapOptions = D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
            let image = self
                .context
                .CreateBitmapFromDxgiSurface(&surface, Some(&options))?;
            self.context.SetTarget(&image);
            self.context.SetTransform(&Matrix3x2 {
                M11: bw as f32 / self.width,
                M22: bh as f32 / self.height,
                ..Default::default()
            });
        }
        self.dimensions = (width, height);
        Ok(())
    }

    /// Run the rail's arrival and dismissal on the compositor, even when the
    /// Rust event loop is sleeping. The decoder surface is a separate HWND.
    pub fn show_panel(&mut self, visible: bool, playing: bool) -> Result<()> {
        if !playing && !self.panel_visible {
            unsafe {
                self.fade.SetOpacity2(1.)?;
                self.visual.SetOffsetY2(0.)?;
                self.composition.Commit()?;
            }
            self.panel_visible = true;
        } else if playing && self.panel_visible != visible {
            let duration: f32 = if visible { 0.30 } else { 0.70 };
            let travel = 13. * self.scale;
            let ramp = |start: f32, end: f32| -> Result<IDCompositionAnimation> {
                let delta = end - start;
                unsafe {
                    let animation = self.composition.CreateAnimation()?;
                    animation.AddCubic(
                        0.,
                        start,
                        3. * delta / duration,
                        -3. * delta / duration.powi(2),
                        delta / duration.powi(3),
                    )?;
                    animation.End(duration as f64, end)?;
                    Ok(animation)
                }
            };
            let alpha = if visible {
                ramp(0., 1.)?
            } else {
                ramp(1., 0.)?
            };
            let slide = if visible {
                ramp(travel, 0.)?
            } else {
                ramp(0., travel)?
            };
            unsafe {
                self.fade.SetOpacity(&alpha)?;
                self.visual.SetOffsetY(&slide)?;
                self.composition.Commit()?;
            }
            self.panel_visible = visible;
        }
        Ok(())
    }

    pub fn begin(&self) {
        unsafe {
            self.context.BeginDraw();
            self.context.Clear(None);
        }
    }

    #[cfg(test)]
    pub fn capture(&self, path: &std::path::Path) -> Result<()> {
        // Only used by the opt-in native renderer test, before Present.
        unsafe {
            self.context.EndDraw(None, None)?;
            let source: Bitmap = self.context.GetTarget()?.cast()?;
            let size = source.GetPixelSize();
            let mut props = properties();
            props.bitmapOptions = D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
            let bitmap = self.context.CreateBitmap(size, None, 0, &props)?;
            bitmap.CopyFromBitmap(None, &source, None)?;
            let mapped = bitmap.Map(D2D1_MAP_OPTIONS_READ)?;
            let mut pixels = Vec::with_capacity((size.width * size.height * 4) as usize);
            for row in 0..size.height {
                let start = mapped.bits.add((row * mapped.pitch) as usize);
                let data = std::slice::from_raw_parts(start, size.width as usize * 4);
                for p in data.as_chunks::<4>().0 {
                    pixels.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
                }
            }
            bitmap.Unmap()?;
            let mut encoder = png::Encoder::new(
                std::fs::File::create(path).unwrap(),
                size.width,
                size.height,
            );
            encoder.set_color(png::ColorType::Rgba);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&pixels)
                .unwrap();
        }
        Ok(())
    }

    pub fn present(&self) -> Result<()> {
        unsafe {
            self.context.EndDraw(None, None)?;
            self.swap.Present(1, DXGI_PRESENT(0)).ok()
        }
    }

    pub fn upload(&self, pixels: &Pixels) -> Result<Bitmap> {
        pixels.upload(&self.context)
    }

    pub fn skip_mark(&self, r: Rect, forward: bool, color: Color) {
        let center = ((r.left + r.right) * 0.5, (r.top + r.bottom) * 0.5 + 2.);
        let direction = if forward { -1. } else { 1. };
        let radius = 21.;
        self.border(
            rect(
                center.0 - radius,
                center.1 - radius,
                radius * 2.,
                radius * 2.,
            ),
            radius,
            2.9,
            color,
        );
        for n in 0..9 {
            let d = n as f32;
            for dy in [-1., 1.] {
                self.fill(
                    rect(
                        center.0 + direction * (d - 2.) - 1.4,
                        center.1 - radius + d * dy * 0.75 - 1.4,
                        2.8,
                        2.8,
                    ),
                    1.4,
                    color,
                );
            }
        }
    }

    pub fn transport(&self, r: Rect, size: f32, playing: bool, color: Color) {
        let (x, y) = ((r.left + r.right) * 0.5, (r.top + r.bottom) * 0.5);
        let unit = size / 24.;
        if playing {
            for offset in [-8., 2.5] {
                self.fill(
                    rect(x + offset * unit, y - 10. * unit, 5.5 * unit, 20. * unit),
                    1.6 * unit,
                    color,
                );
            }
            return;
        }
        // SAFETY: both resources belong to this canvas. Restore the previous
        // viewport after drawing so following UI and text keep their DPI scale.
        unsafe {
            let mut previous = Matrix3x2::default();
            self.context.GetTransform(&mut previous);
            self.context.SetTransform(
                &(Matrix3x2 {
                    M11: unit,
                    M22: unit,
                    M31: x,
                    M32: y,
                    ..Default::default()
                } * previous),
            );
            self.brush.SetColor(&color);
            self.context
                .FillGeometry(&self.play_icon, &self.brush, None);
            self.context.SetTransform(&previous);
        }
    }

    pub fn fill(&self, r: Rect, radius: f32, color: Color) {
        unsafe {
            self.brush.SetColor(&color);
            self.context.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: r,
                    radiusX: radius,
                    radiusY: radius,
                },
                &self.brush,
            );
        }
    }

    pub fn border(&self, r: Rect, radius: f32, width: f32, color: Color) {
        unsafe {
            self.brush.SetColor(&color);
            self.context.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: r,
                    radiusX: radius,
                    radiusY: radius,
                },
                &self.brush,
                width,
                None,
            );
        }
    }

    pub fn shade(&self, r: Rect, horizontal: bool, from: Color, to: Color) {
        self.shaded_surface(r, horizontal, 0., from, to);
    }

    pub fn material(&self, r: Rect, radius: f32, from: Color, to: Color) {
        self.shaded_surface(r, false, radius, from, to);
    }

    pub fn shaded_surface(&self, r: Rect, horizontal: bool, radius: f32, from: Color, to: Color) {
        let target: &ID2D1RenderTarget = &self.context;
        unsafe {
            let Ok(stops) = target.CreateGradientStopCollection(
                &[
                    D2D1_GRADIENT_STOP {
                        position: 0.,
                        color: from,
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.,
                        color: to,
                    },
                ],
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            ) else {
                return;
            };
            let start = Vector2 {
                X: r.left,
                Y: r.top,
            };
            let end = if horizontal {
                Vector2 {
                    X: r.right,
                    Y: r.top,
                }
            } else {
                Vector2 {
                    X: r.left,
                    Y: r.bottom,
                }
            };
            if let Ok(brush) = target.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: start,
                    endPoint: end,
                },
                None,
                &stops,
            ) {
                if radius > 0. {
                    target.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: r,
                            radiusX: radius,
                            radiusY: radius,
                        },
                        &brush,
                    );
                } else {
                    target.FillRectangle(&r, &brush);
                }
            }
        }
    }

    pub fn image(&self, bitmap: &Bitmap, r: Rect, radius: f32, alpha: f32) {
        unsafe {
            let size = bitmap.GetPixelSize();
            let (w, h) = (size.width as f32, size.height as f32);
            let scale = ((r.right - r.left) / w).max((r.bottom - r.top) / h);
            let Ok(brush) = self.context.CreateBitmapBrush(bitmap, None, None) else {
                return;
            };
            let sx = if bitmap == &self.backdrop {
                -scale
            } else {
                scale
            };
            brush.SetTransform(&Matrix3x2 {
                M11: sx,
                M22: scale,
                M31: (r.left + r.right - w * sx) / 2.,
                M32: if bitmap == &self.backdrop {
                    r.top
                } else {
                    (r.top + r.bottom - h * scale) / 2.
                },
                ..Default::default()
            });
            brush.SetOpacity(alpha);
            self.context.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: r,
                    radiusX: radius,
                    radiusY: radius,
                },
                &brush,
            );
        }
    }

    fn format(&self, face: Face, size: u16, center: bool) -> Result<IDWriteTextFormat> {
        let key = (face, size, center);
        if let Some(format) = self.formats.borrow().get(&key) {
            return Ok(format.clone());
        }
        let family = if face == Face::Icon {
            w!("Segoe MDL2 Assets")
        } else {
            w!("Segoe UI")
        };
        let weight = if face == Face::Display {
            DWRITE_FONT_WEIGHT_BLACK
        } else if face == Face::Bold {
            DWRITE_FONT_WEIGHT_BOLD
        } else {
            DWRITE_FONT_WEIGHT_NORMAL
        };
        unsafe {
            let format = self.write.CreateTextFormat(
                family,
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size as f32,
                w!("en-us"),
            )?;
            format.SetParagraphAlignment(if face == Face::Body {
                DWRITE_PARAGRAPH_ALIGNMENT_NEAR
            } else {
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER
            })?;
            format.SetWordWrapping(if face == Face::Body {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            })?;
            if center {
                format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            }
            let sign = self.write.CreateEllipsisTrimmingSign(&format)?;
            format.SetTrimming(
                &DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    ..Default::default()
                },
                &sign,
            )?;
            self.formats.borrow_mut().insert(key, format.clone());
            Ok(format)
        }
    }

    pub fn text(&self, value: &str, r: Rect, face: Face, size: u16, center: bool, color: Color) {
        let Ok(format) = self.format(face, size, center) else {
            return;
        };
        unsafe {
            self.brush.SetColor(&color);
            self.context.DrawText(
                &value.encode_utf16().collect::<Vec<_>>(),
                &format,
                &r,
                &self.brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
}
