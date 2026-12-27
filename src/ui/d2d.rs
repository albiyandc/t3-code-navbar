use crate::theme::Rgba;
use std::ffi::c_void;
use std::path::Path;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{GENERIC_WRITE, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
    D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1Factory1,
    ID2D1SolidColorBrush, ID2D1StrokeStyle, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BITMAP_PROPERTIES, D2D1_CAP_STYLE_ROUND, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_FEATURE_LEVEL_DEFAULT, D2D1_LINE_JOIN_ROUND, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES, D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory5, IDWriteFontCollection1, IDWriteFontFile,
    IDWriteFontSetBuilder1, IDWriteInMemoryFontFileLoader, IDWriteTextFormat, IDWriteTextLayout,
    IDWriteTypography, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_FEATURE,
    DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_MEDIUM,
    DWRITE_FONT_WEIGHT_REGULAR, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_RANGE,
    DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
    SRCCOPY,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA,
    GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapDitherTypeNone,
    WICBitmapEncoderNoCache, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::WindowsAndMessaging::HWND_DESKTOP;

static FONT_REGULAR: &[u8] = include_bytes!("../../assets/fonts/PlusJakartaSans-Regular.ttf");
static FONT_MEDIUM: &[u8] = include_bytes!("../../assets/fonts/PlusJakartaSans-Medium.ttf");
static FONT_SEMIBOLD: &[u8] = include_bytes!("../../assets/fonts/PlusJakartaSans-SemiBold.ttf");
static FONT_BOLD: &[u8] = include_bytes!("../../assets/fonts/PlusJakartaSans-Bold.ttf");
static ICON_ANTIGRAVITY: &[u8] = include_bytes!("../../assets/icons/antigravity.png");
static ICON_CLAUDE: &[u8] = include_bytes!("../../assets/icons/claude.png");
static ICON_OPENAI_DARK: &[u8] = include_bytes!("../../assets/icons/openai-dark.png");
static ICON_OPENAI_LIGHT: &[u8] = include_bytes!("../../assets/icons/openai-light.png");

pub struct DecodedIcon {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

pub const FONT_FAMILY: PCWSTR = w!("Plus Jakarta Sans");

#[derive(Debug, Clone, Copy)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    pub fn to_d2d(self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.x,
            top: self.y,
            right: self.x + self.w,
            bottom: self.y + self.h,
        }
    }
}

pub struct GfxContext {
    pub d2d_factory: ID2D1Factory1,
    pub dwrite: IDWriteFactory5,
    pub font_collection: IDWriteFontCollection1,
    pub round_stroke: ID2D1StrokeStyle,
    pub wic: IWICImagingFactory,
    pub icon_antigravity: DecodedIcon,
    pub icon_claude: DecodedIcon,
    pub icon_openai_dark: DecodedIcon,
    pub icon_openai_light: DecodedIcon,
    // Keep loader registered for the lifetime of GfxContext so DirectWrite retains embedded fonts.
    _font_loader: IDWriteInMemoryFontFileLoader,
}

impl GfxContext {
    pub fn new() -> Result<Self, String> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);

            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                    .map_err(|e| format!("D2D1CreateFactory failed: {e}"))?;

            let dwrite: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|e| format!("DWriteCreateFactory failed: {e}"))?;

            let font_loader = dwrite
                .CreateInMemoryFontFileLoader()
                .map_err(|e| format!("CreateInMemoryFontFileLoader failed: {e}"))?;
            dwrite
                .RegisterFontFileLoader(&font_loader)
                .map_err(|e| format!("RegisterFontFileLoader failed: {e}"))?;

            let builder: IDWriteFontSetBuilder1 = dwrite
                .CreateFontSetBuilder()
                .map_err(|e| format!("CreateFontSetBuilder failed: {e}"))?;

            for data in [FONT_REGULAR, FONT_MEDIUM, FONT_SEMIBOLD, FONT_BOLD] {
                let ff: IDWriteFontFile = font_loader
                    .CreateInMemoryFontFileReference(
                        &dwrite,
                        data.as_ptr() as *const c_void,
                        data.len() as u32,
                        None,
                    )
                    .map_err(|e| format!("CreateInMemoryFontFileReference failed: {e}"))?;
                builder
                    .AddFontFile(&ff)
                    .map_err(|e| format!("AddFontFile failed: {e}"))?;
            }

            let font_set = builder
                .CreateFontSet()
                .map_err(|e| format!("CreateFontSet failed: {e}"))?;
            let font_collection = dwrite
                .CreateFontCollectionFromFontSet(&font_set)
                .map_err(|e| format!("CreateFontCollectionFromFontSet failed: {e}"))?;

            let props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 4.0,
                ..Default::default()
            };
            let round_stroke = ID2D1Factory::CreateStrokeStyle(&d2d_factory, &props, None)
                .map_err(|e| format!("CreateStrokeStyle failed: {e}"))?;

            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| format!("WICImagingFactory failed: {e}"))?;

            let icon_antigravity = decode_png_icon(&wic, ICON_ANTIGRAVITY)?;
            let icon_claude = decode_png_icon(&wic, ICON_CLAUDE)?;
            let icon_openai_dark = decode_png_icon(&wic, ICON_OPENAI_DARK)?;
            let icon_openai_light = decode_png_icon(&wic, ICON_OPENAI_LIGHT)?;

            Ok(Self {
                d2d_factory,
                dwrite,
                font_collection,
                round_stroke,
                wic,
                icon_antigravity,
                icon_claude,
                icon_openai_dark,
                icon_openai_light,
                _font_loader: font_loader,
            })
        }
    }

    pub fn text_layout(
        &self,
        text: &str,
        size: f32,
        weight: u32,
        max_w: f32,
        max_h: f32,
        align: DWRITE_TEXT_ALIGNMENT,
        tabular_nums: bool,
        wrap: bool,
    ) -> Result<IDWriteTextLayout, String> {
        let dw_weight = match weight {
            700.. => DWRITE_FONT_WEIGHT_BOLD,
            600..=699 => DWRITE_FONT_WEIGHT_SEMI_BOLD,
            500..=599 => DWRITE_FONT_WEIGHT_MEDIUM,
            _ => DWRITE_FONT_WEIGHT_REGULAR,
        };
        unsafe {
            let fmt: IDWriteTextFormat = self
                .dwrite
                .CreateTextFormat(
                    FONT_FAMILY,
                    &self.font_collection,
                    dw_weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("en-us"),
                )
                .map_err(|e| format!("CreateTextFormat failed: {e}"))?;
            let _ = fmt.SetTextAlignment(align);
            let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            if !wrap {
                let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            }

            let utf16: Vec<u16> = text.encode_utf16().collect();
            let layout = self
                .dwrite
                .CreateTextLayout(&utf16, &fmt, max_w.max(1.0), max_h.max(1.0))
                .map_err(|e| format!("CreateTextLayout failed: {e}"))?;

            if tabular_nums && !utf16.is_empty() {
                let typo: IDWriteTypography = self
                    .dwrite
                    .CreateTypography()
                    .map_err(|e| format!("CreateTypography failed: {e}"))?;
                typo.AddFontFeature(DWRITE_FONT_FEATURE {
                    nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
                    parameter: 1,
                })
                .map_err(|e| format!("AddFontFeature failed: {e}"))?;
                let _ = layout.SetTypography(
                    &typo,
                    DWRITE_TEXT_RANGE {
                        startPosition: 0,
                        length: utf16.len() as u32,
                    },
                );
            }
            Ok(layout)
        }
    }

    #[allow(dead_code)]
    pub fn measure_text_width(&self, text: &str, size: f32, weight: u32, tabular_nums: bool) -> f32 {
        let Ok(layout) = self.text_layout(
            text,
            size,
            weight,
            2000.0,
            64.0,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            tabular_nums,
            false,
        ) else {
            return text.len() as f32 * size * 0.55;
        };
        let mut metrics = Default::default();
        unsafe {
            let _ = layout.GetMetrics(&mut metrics);
        }
        metrics.widthIncludingTrailingWhitespace
    }
}

pub struct DibSurface {
    pub mem_dc: HDC,
    bitmap: HBITMAP,
    old_obj: HGDIOBJ,
    bits: *mut u8,
    pub width: i32,
    pub height: i32,
    pub target: ID2D1DCRenderTarget,
}

impl DibSurface {
    pub fn new(gfx: &GfxContext, width: i32, height: i32, is_glass: bool) -> Result<Self, String> {
        let w = width.max(1);
        let h = height.max(1);
        unsafe {
            let screen_dc = GetDC(HWND_DESKTOP);
            let mem_dc = CreateCompatibleDC(screen_dc);
            ReleaseDC(HWND_DESKTOP, screen_dc);

            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bitmap = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
                .map_err(|e| format!("CreateDIBSection failed: {e}"))?;
            let old_obj = SelectObject(mem_dc, bitmap);

            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let target = gfx
                .d2d_factory
                .CreateDCRenderTarget(&props)
                .map_err(|e| format!("CreateDCRenderTarget failed: {e}"))?;

            // Grayscale avoids ClearType subpixel alpha corruption over DWM acrylic surfaces.
            target.SetTextAntialiasMode(if is_glass {
                D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE
            } else {
                D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE
            });

            let rect = RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            };
            target
                .BindDC(mem_dc, &rect)
                .map_err(|e| format!("BindDC failed: {e}"))?;

            Ok(Self {
                mem_dc,
                bitmap,
                old_obj,
                bits: bits as *mut u8,
                width: w,
                height: h,
                target,
            })
        }
    }

    pub fn resize(&mut self, gfx: &GfxContext, width: i32, height: i32, is_glass: bool) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        if self.width == w && self.height == h {
            return Ok(());
        }
        *self = Self::new(gfx, w, h, is_glass)?;
        Ok(())
    }

    pub fn blit_to(&self, dst_dc: HDC) {
        unsafe {
            let _ = BitBlt(dst_dc, 0, 0, self.width, self.height, self.mem_dc, 0, 0, SRCCOPY);
        }
    }

    pub fn pixels(&self) -> &[u8] {
        let len = (self.width as usize) * (self.height as usize) * 4;
        unsafe { std::slice::from_raw_parts(self.bits, len) }
    }

    pub fn save_png(&self, gfx: &GfxContext, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        unsafe {
            let stream = gfx
                .wic
                .CreateStream()
                .map_err(|e| format!("WIC CreateStream failed: {e}"))?;
            let path_h = HSTRING::from(path.to_string_lossy().as_ref());
            stream
                .InitializeFromFilename(&path_h, GENERIC_WRITE.0)
                .map_err(|e| format!("InitializeFromFilename failed: {e}"))?;

            let encoder = gfx
                .wic
                .CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())
                .map_err(|e| format!("CreateEncoder failed: {e}"))?;
            encoder
                .Initialize(&stream, WICBitmapEncoderNoCache)
                .map_err(|e| format!("Encoder Initialize failed: {e}"))?;

            let mut frame = None;
            encoder
                .CreateNewFrame(&mut frame, std::ptr::null_mut())
                .map_err(|e| format!("CreateNewFrame failed: {e}"))?;
            let frame = frame.ok_or_else(|| "WIC frame was null".to_string())?;
            frame
                .Initialize(None)
                .map_err(|e| format!("Frame Initialize failed: {e}"))?;
            frame
                .SetSize(self.width as u32, self.height as u32)
                .map_err(|e| format!("Frame SetSize failed: {e}"))?;

            let mut fmt = GUID_WICPixelFormat32bppBGRA;
            frame
                .SetPixelFormat(&mut fmt)
                .map_err(|e| format!("SetPixelFormat failed: {e}"))?;

            // Un-premultiply so standard PNG viewers see true colors on transparent corners.
            let mut straight = self.pixels().to_vec();
            for px in straight.chunks_exact_mut(4) {
                let a = px[3] as u32;
                if a > 0 && a < 255 {
                    px[0] = ((px[0] as u32 * 255 + a / 2) / a).min(255) as u8;
                    px[1] = ((px[1] as u32 * 255 + a / 2) / a).min(255) as u8;
                    px[2] = ((px[2] as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
            let _ = GUID_WICPixelFormat32bppPBGRA;
            let stride = (self.width as u32) * 4;
            frame
                .WritePixels(self.height as u32, stride, &straight)
                .map_err(|e| format!("WritePixels failed: {e}"))?;
            frame
                .Commit()
                .map_err(|e| format!("Frame Commit failed: {e}"))?;
            encoder
                .Commit()
                .map_err(|e| format!("Encoder Commit failed: {e}"))?;
        }
        Ok(())
    }
}

impl Drop for DibSurface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.mem_dc, self.old_obj);
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.mem_dc);
        }
    }
}

pub struct Canvas<'a> {
    pub gfx: &'a GfxContext,
    pub rt: &'a ID2D1DCRenderTarget,
    #[allow(dead_code)]
    pub scale: f32,
}

impl<'a> Canvas<'a> {
    pub fn new(gfx: &'a GfxContext, rt: &'a ID2D1DCRenderTarget, scale: f32) -> Self {
        Self { gfx, rt, scale }
    }

    pub fn brush(&self, color: Rgba) -> Option<ID2D1SolidColorBrush> {
        unsafe { self.rt.CreateSolidColorBrush(&color.to_d2d(), None).ok() }
    }

    pub fn fill_round_rect(&self, rect: RectF, radius: f32, color: Rgba) {
        let Some(brush) = self.brush(color) else { return };
        let rr = D2D1_ROUNDED_RECT {
            rect: rect.to_d2d(),
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.rt.FillRoundedRectangle(&rr, &brush);
        }
    }

    pub fn stroke_round_rect(&self, rect: RectF, radius: f32, color: Rgba, width: f32) {
        let Some(brush) = self.brush(color) else { return };
        let inset = width * 0.5;
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: rect.x + inset,
                top: rect.y + inset,
                right: rect.x + rect.w - inset,
                bottom: rect.y + rect.h - inset,
            },
            radiusX: (radius - inset).max(0.0),
            radiusY: (radius - inset).max(0.0),
        };
        unsafe {
            self.rt.DrawRoundedRectangle(&rr, &brush, width, None);
        }
    }

    pub fn fill_rect(&self, rect: RectF, color: Rgba) {
        let Some(brush) = self.brush(color) else { return };
        unsafe {
            self.rt.FillRectangle(&rect.to_d2d(), &brush);
        }
    }

    pub fn fill_circle(&self, cx: f32, cy: f32, r: f32, color: Rgba) {
        let Some(brush) = self.brush(color) else { return };
        let ell = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.rt.FillEllipse(&ell, &brush);
        }
    }

    pub fn stroke_circle(&self, cx: f32, cy: f32, r: f32, color: Rgba, width: f32) {
        let Some(brush) = self.brush(color) else { return };
        let ell = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.rt.DrawEllipse(&ell, &brush, width, None);
        }
    }

    pub fn draw_line(&self, x1: f32, y1: f32, x2: f32, y2: f32, color: Rgba, width: f32) {
        let Some(brush) = self.brush(color) else { return };
        unsafe {
            self.rt.DrawLine(
                D2D_POINT_2F { x: x1, y: y1 },
                D2D_POINT_2F { x: x2, y: y2 },
                &brush,
                width,
                &self.gfx.round_stroke,
            );
        }
    }

    pub fn draw_text(
        &self,
        text: &str,
        rect: RectF,
        size: f32,
        weight: u32,
        color: Rgba,
        align: DWRITE_TEXT_ALIGNMENT,
        tabular_nums: bool,
    ) {
        let Some(brush) = self.brush(color) else { return };
        let Ok(layout) = self
            .gfx
            .text_layout(text, size, weight, rect.w, rect.h, align, tabular_nums, false)
        else {
            return;
        };
        unsafe {
            self.rt.DrawTextLayout(
                D2D_POINT_2F {
                    x: rect.x,
                    y: rect.y,
                },
                &layout,
                &brush,
                windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
        }
    }

    pub fn draw_text_wrapped(
        &self,
        text: &str,
        rect: RectF,
        size: f32,
        weight: u32,
        color: Rgba,
        align: DWRITE_TEXT_ALIGNMENT,
        tabular_nums: bool,
    ) {
        let Some(brush) = self.brush(color) else { return };
        let Ok(layout) = self
            .gfx
            .text_layout(text, size, weight, rect.w, rect.h, align, tabular_nums, true)
        else {
            return;
        };
        unsafe {
            self.rt.DrawTextLayout(
                D2D_POINT_2F {
                    x: rect.x,
                    y: rect.y,
                },
                &layout,
                &brush,
                windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
        }
    }

    pub fn draw_focus_ring(&self, rect: RectF, radius: f32, color: Rgba) {
        let expanded = RectF::new(rect.x - 1.5, rect.y - 1.5, rect.w + 3.0, rect.h + 3.0);
        self.stroke_round_rect(expanded, radius + 1.5, color, 2.0);
    }

    pub fn draw_decoded_icon(&self, icon: &DecodedIcon, x: f32, y: f32, size: f32, opacity: f32) {
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let sz = D2D_SIZE_U {
            width: icon.width,
            height: icon.height,
        };
        let dest = RectF::new(x, y, size, size).to_d2d();
        unsafe {
            let Ok(bmp) = self.rt.CreateBitmap(
                sz,
                Some(icon.pixels.as_ptr() as *const c_void),
                icon.width * 4,
                &props,
            ) else {
                return;
            };
            self.rt.DrawBitmap(
                &bmp,
                Some(&dest),
                opacity,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
    }

    /// Phosphor `gear-six` (regular) style icon rendered via Direct2D PathGeometry.
    pub fn draw_icon_gear(&self, x: f32, y: f32, size: f32, color: Rgba) {
        let Some(brush) = self.brush(color) else { return };
        let cx = x + size * 0.5;
        let cy = y + size * 0.5;
        let scale = size / 24.0;
        let stroke = (1.65 * scale).max(1.1);

        // 6-tooth rounded gear profile in normalized polar coordinates
        // (outer radius 9.4, valley radius 7.1, tooth center every 60 deg).
        let pt = |angle: f32, r: f32| D2D_POINT_2F {
            x: cx + angle.cos() * r * scale,
            y: cy + angle.sin() * r * scale,
        };

        let n = 6usize;
        let step = std::f32::consts::TAU / n as f32;
        let r_out = 9.4_f32;
        let r_in = 7.0_f32;
        // Start slightly before the first tooth (top = -PI/2)
        let base = -std::f32::consts::FRAC_PI_2;

        unsafe {
            let Ok(geom) = self.gfx.d2d_factory.CreatePathGeometry() else {
                return;
            };
            let Ok(sink) = geom.Open() else { return };

            let p0 = pt(base - 0.16, r_out);
            sink.BeginFigure(
                p0,
                windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_HOLLOW,
            );
            for i in 0..n {
                let a = base + i as f32 * step;
                let a_next = a + step;
                // Flat/slightly arched tooth crest
                sink.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                    point1: pt(a - 0.06, r_out + 0.35),
                    point2: pt(a + 0.06, r_out + 0.35),
                    point3: pt(a + 0.16, r_out),
                });
                // Right flank descending to valley
                sink.AddLine(pt(a + 0.25, r_in + 0.35));
                // Smooth valley curve to next tooth's left flank
                sink.AddBezier(&windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                    point1: pt(a + 0.36, r_in - 0.2),
                    point2: pt(a_next - 0.36, r_in - 0.2),
                    point3: pt(a_next - 0.25, r_in + 0.35),
                });
                // Left flank ascending to next tooth crest
                sink.AddLine(pt(a_next - 0.16, r_out));
            }
            sink.EndFigure(windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            self.rt.DrawGeometry(&geom, &brush, stroke, None);
        }

        // Center hole circle (Phosphor gear-six proportion)
        self.stroke_circle(cx, cy, 3.0 * scale, color, stroke);
    }

    pub fn draw_icon_fail_triangle(&self, x: f32, y: f32, size: f32, color: Rgba) {
        let Some(brush) = self.brush(color) else { return };
        let pt = |px: f32, py: f32| D2D_POINT_2F { x: x + px * size, y: y + py * size };
        unsafe {
            let Ok(geom) = self.gfx.d2d_factory.CreatePathGeometry()
            else {
                return;
            };
            let Ok(sink) = geom.Open() else { return };
            sink.BeginFigure(
                pt(0.5, 0.08),
                windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_FILLED,
            );
            sink.AddLine(pt(0.95, 0.90));
            sink.AddLine(pt(0.05, 0.90));
            sink.EndFigure(windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            self.rt.FillGeometry(&geom, &brush, None);
        }
    }

    pub fn draw_chevron_down(&self, cx: f32, cy: f32, size: f32, color: Rgba) {
        let hw = size * 0.5;
        let hh = size * 0.28;
        self.draw_line(cx - hw, cy - hh, cx, cy + hh, color, 1.4);
        self.draw_line(cx, cy + hh, cx + hw, cy - hh, color, 1.4);
    }

    pub fn draw_icon_minimize(&self, cx: f32, cy: f32, color: Rgba) {
        self.draw_line(cx - 5.0, cy + 0.5, cx + 5.0, cy + 0.5, color, 1.2);
    }

    pub fn draw_icon_maximize(&self, cx: f32, cy: f32, color: Rgba) {
        self.stroke_round_rect(RectF::new(cx - 4.5, cy - 4.5, 9.0, 9.0), 1.0, color, 1.15);
    }

    pub fn draw_icon_close(&self, cx: f32, cy: f32, color: Rgba) {
        self.draw_line(cx - 4.5, cy - 4.5, cx + 4.5, cy + 4.5, color, 1.25);
        self.draw_line(cx + 4.5, cy - 4.5, cx - 4.5, cy + 4.5, color, 1.25);
    }

    pub fn draw_icon_pace_trend(&self, x: f32, y: f32, size: f32, dir: i8, color: Rgba) {
        let s = |v: f32| v / 12.0 * size;
        let sw = (1.35 / 12.0 * size).max(1.0);
        if dir > 0 {
            self.draw_line(x + s(2.2), y + s(9.4), x + s(9.6), y + s(2.8), color, sw);
            self.draw_line(x + s(4.8), y + s(2.8), x + s(9.6), y + s(2.8), color, sw);
            self.draw_line(x + s(9.6), y + s(2.8), x + s(9.6), y + s(7.6), color, sw);
        } else if dir < 0 {
            self.draw_line(x + s(2.2), y + s(3.2), x + s(9.6), y + s(9.6), color, sw);
            self.draw_line(x + s(9.6), y + s(4.8), x + s(9.6), y + s(9.6), color, sw);
            self.draw_line(x + s(9.6), y + s(9.6), x + s(4.8), y + s(9.6), color, sw);
        } else {
            self.draw_line(x + s(1.8), y + s(6.0), x + s(10.0), y + s(6.0), color, sw);
            self.draw_line(x + s(7.2), y + s(3.2), x + s(10.0), y + s(6.0), color, sw);
            self.draw_line(x + s(10.0), y + s(6.0), x + s(7.2), y + s(8.8), color, sw);
        }
    }
}

pub fn d2d_color_clear_transparent() -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    }
}

#[allow(dead_code)]
pub fn font_weight_regular() -> u32 {
    DWRITE_FONT_WEIGHT_REGULAR.0 as u32
}

#[allow(dead_code)]
pub fn font_weight_from_dw(w: DWRITE_FONT_WEIGHT) -> u32 {
    w.0 as u32
}

fn decode_png_icon(wic: &IWICImagingFactory, bytes: &[u8]) -> Result<DecodedIcon, String> {
    unsafe {
        let stream = wic
            .CreateStream()
            .map_err(|e| format!("Icon CreateStream failed: {e}"))?;
        stream
            .InitializeFromMemory(bytes)
            .map_err(|e| format!("Icon InitializeFromMemory failed: {e}"))?;
        let decoder = wic
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)
            .map_err(|e| format!("Icon CreateDecoderFromStream failed: {e}"))?;
        let frame = decoder
            .GetFrame(0)
            .map_err(|e| format!("Icon GetFrame failed: {e}"))?;
        let converter = wic
            .CreateFormatConverter()
            .map_err(|e| format!("Icon CreateFormatConverter failed: {e}"))?;
        converter
            .Initialize(
                &frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .map_err(|e| format!("Icon converter Initialize failed: {e}"))?;
        let mut width = 0u32;
        let mut height = 0u32;
        converter
            .GetSize(&mut width, &mut height)
            .map_err(|e| format!("Icon GetSize failed: {e}"))?;
        let stride = width * 4;
        let mut pixels = vec![0u8; (stride * height) as usize];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut pixels)
            .map_err(|e| format!("Icon CopyPixels failed: {e}"))?;
        Ok(DecodedIcon {
            width,
            height,
            pixels,
        })
    }
}
