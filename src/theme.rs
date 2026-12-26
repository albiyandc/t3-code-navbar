use crate::config::{GlassSurface, ThemeMode};
use windows::core::w;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};

#[derive(Debug, Clone, Copy)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const fn hex(rrggbb: u32, a: u8) -> Self {
        Self {
            r: ((rrggbb >> 16) & 0xFF) as u8,
            g: ((rrggbb >> 8) & 0xFF) as u8,
            b: (rrggbb & 0xFF) as u8,
            a,
        }
    }

    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    pub fn to_d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: self.r as f32 / 255.0,
            g: self.g as f32 / 255.0,
            b: self.b as f32 / 255.0,
            a: self.a as f32 / 255.0,
        }
    }

    /// Packed as AABBGGRR for SetWindowCompositionAttribute accent policies.
    pub fn to_abgr(self) -> u32 {
        ((self.a as u32) << 24)
            | ((self.b as u32) << 16)
            | ((self.g as u32) << 8)
            | (self.r as u32)
    }

    /// Alpha-adjusted tint for acrylic backdrop when GlassSurface is Subtle or Medium.
    pub fn acrylic_tint(self, glass: GlassSurface) -> u32 {
        let a = match glass {
            GlassSurface::Subtle => self.a,
            GlassSurface::Medium => (self.a as f32 * 0.78).round().clamp(110.0, 235.0) as u8,
            GlassSurface::Off => 255,
        };
        self.with_alpha(a).to_abgr()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub is_light: bool,
    pub taskbar_glass: Rgba,
    pub taskbar_glass_active: Rgba,
    pub taskbar_border_active: Rgba,
    pub flyout_glass: Rgba,
    pub flyout_border: Rgba,
    pub flyout_card_bg: Rgba,
    pub flyout_card_border: Rgba,
    pub settings_base: Rgba,
    pub settings_titlebar: Rgba,
    pub settings_row_group: Rgba,
    pub settings_input: Rgba,
    pub settings_input_hover: Rgba,
    pub settings_divider: Rgba,
    pub chip_bg: Rgba,
    pub chip_hover: Rgba,
    pub status_fail_bg: Rgba,
    pub text_primary: Rgba,
    pub text_secondary: Rgba,
    pub text_muted: Rgba,
    pub text_dim: Rgba,
    pub accent: Rgba,
    pub on_accent: Rgba,
    pub switch_off_bg: Rgba,
    pub switch_off_thumb: Rgba,
    pub mint: Rgba,
    pub coral: Rgba,
    pub coral_bg: Rgba,
    pub amber: Rgba,
    pub neutral_bar: Rgba,
    pub track: Rgba,
    pub focus_ring: Rgba,
}

impl ThemePalette {
    pub fn black() -> Self {
        Self {
            is_light: false,
            taskbar_glass: Rgba::hex(0x0E0E10, 0xFF),
            taskbar_glass_active: Rgba::hex(0x16161A, 0xFF),
            taskbar_border_active: Rgba::hex(0x000000, 0x00),
            flyout_glass: Rgba::hex(0x101013, 0xDE),
            flyout_border: Rgba::hex(0xFFFFFF, 0x20),
            flyout_card_bg: Rgba::hex(0xFFFFFF, 0x0A),
            flyout_card_border: Rgba::hex(0xFFFFFF, 0x16),
            settings_base: Rgba::hex(0x0F0F12, 0xFF),
            settings_titlebar: Rgba::hex(0x131317, 0xFF),
            settings_row_group: Rgba::hex(0x17171B, 0xFF),
            settings_input: Rgba::hex(0x222227, 0xFF),
            settings_input_hover: Rgba::hex(0x2B2B32, 0xFF),
            settings_divider: Rgba::hex(0xFFFFFF, 0x0E),
            chip_bg: Rgba::hex(0x18181C, 0xFF),
            chip_hover: Rgba::hex(0x26262C, 0xFF),
            status_fail_bg: Rgba::hex(0x2B161C, 0xFF),
            text_primary: Rgba::hex(0xF2F2F5, 0xFF),
            text_secondary: Rgba::hex(0xC4C4CC, 0xFF),
            text_muted: Rgba::hex(0x9E9EA8, 0xFF),
            text_dim: Rgba::hex(0x8E8E99, 0xFF),
            accent: Rgba::hex(0xEAEAEF, 0xFF),
            on_accent: Rgba::hex(0x0E0E11, 0xFF),
            switch_off_bg: Rgba::hex(0x2E2E36, 0xFF),
            switch_off_thumb: Rgba::hex(0xA1A1AD, 0xFF),
            mint: Rgba::hex(0x6EE7B7, 0xFF),
            coral: Rgba::hex(0xFDA4AF, 0xFF),
            coral_bg: Rgba::hex(0x33161C, 0xFF),
            amber: Rgba::hex(0xFCD34D, 0xFF),
            neutral_bar: Rgba::hex(0xD4D4DC, 0xFF),
            track: Rgba::hex(0xFFFFFF, 0x1A),
            focus_ring: Rgba::hex(0xEAEAEF, 0xFF),
        }
    }

    pub fn dark() -> Self {
        Self {
            is_light: false,
            taskbar_glass: Rgba::hex(0x1C1C22, 0xDA),
            taskbar_glass_active: Rgba::hex(0x25252D, 0xEB),
            taskbar_border_active: Rgba::hex(0xFFFFFF, 0x4E),
            flyout_glass: Rgba::hex(0x18181D, 0xE2),
            flyout_border: Rgba::hex(0xFFFFFF, 0x22),
            flyout_card_bg: Rgba::hex(0xFFFFFF, 0x0B),
            flyout_card_border: Rgba::hex(0xFFFFFF, 0x18),
            settings_base: Rgba::hex(0x18181D, 0xFF),
            settings_titlebar: Rgba::hex(0x1C1C22, 0xFF),
            settings_row_group: Rgba::hex(0x202026, 0xFF),
            settings_input: Rgba::hex(0x2A2A32, 0xFF),
            settings_input_hover: Rgba::hex(0x34343E, 0xFF),
            settings_divider: Rgba::hex(0xFFFFFF, 0x12),
            chip_bg: Rgba::hex(0xFFFFFF, 0x0E),
            chip_hover: Rgba::hex(0xFFFFFF, 0x1C),
            status_fail_bg: Rgba::hex(0x361B22, 0xFF),
            text_primary: Rgba::hex(0xF4F4F7, 0xFF),
            text_secondary: Rgba::hex(0xCCCED6, 0xFF),
            text_muted: Rgba::hex(0xA4A4B0, 0xFF),
            text_dim: Rgba::hex(0x9898A6, 0xFF),
            accent: Rgba::hex(0xEAEAEF, 0xFF),
            on_accent: Rgba::hex(0x0E0E11, 0xFF),
            switch_off_bg: Rgba::hex(0x35353F, 0xFF),
            switch_off_thumb: Rgba::hex(0xACADB9, 0xFF),
            mint: Rgba::hex(0x6EE7B7, 0xFF),
            coral: Rgba::hex(0xFDA4AF, 0xFF),
            coral_bg: Rgba::hex(0x3B1B22, 0xFF),
            amber: Rgba::hex(0xFCD34D, 0xFF),
            neutral_bar: Rgba::hex(0xD8D8E0, 0xFF),
            track: Rgba::hex(0xFFFFFF, 0x1E),
            focus_ring: Rgba::hex(0xF4F4F7, 0xFF),
        }
    }

    pub fn light() -> Self {
        Self {
            is_light: true,
            taskbar_glass: Rgba::hex(0xF4F4F6, 0xDC),
            taskbar_glass_active: Rgba::hex(0xFFFFFF, 0xEB),
            taskbar_border_active: Rgba::hex(0x111116, 0x4A),
            flyout_glass: Rgba::hex(0xFAFAFC, 0xE6),
            flyout_border: Rgba::hex(0x111116, 0x1E),
            flyout_card_bg: Rgba::hex(0x111116, 0x06),
            flyout_card_border: Rgba::hex(0x111116, 0x22),
            settings_base: Rgba::hex(0xF4F4F6, 0xFF),
            settings_titlebar: Rgba::hex(0xEBEBEF, 0xFF),
            settings_row_group: Rgba::hex(0xFFFFFF, 0xFF),
            settings_input: Rgba::hex(0xEAEAEF, 0xFF),
            settings_input_hover: Rgba::hex(0xDFDFE6, 0xFF),
            settings_divider: Rgba::hex(0x111116, 0x18),
            chip_bg: Rgba::hex(0x111116, 0x0B),
            chip_hover: Rgba::hex(0x111116, 0x16),
            status_fail_bg: Rgba::hex(0xFDECEF, 0xFF),
            text_primary: Rgba::hex(0x111116, 0xFF),
            text_secondary: Rgba::hex(0x3A3A44, 0xFF),
            text_muted: Rgba::hex(0x52525E, 0xFF),
            text_dim: Rgba::hex(0x5C5C69, 0xFF),
            accent: Rgba::hex(0x18181D, 0xFF),
            on_accent: Rgba::hex(0xFFFFFF, 0xFF),
            switch_off_bg: Rgba::hex(0xD4D4DC, 0xFF),
            switch_off_thumb: Rgba::hex(0x52525E, 0xFF),
            mint: Rgba::hex(0x046C4E, 0xFF),
            coral: Rgba::hex(0xB4233C, 0xFF),
            coral_bg: Rgba::hex(0xFDECEF, 0xFF),
            amber: Rgba::hex(0x92400E, 0xFF),
            neutral_bar: Rgba::hex(0x3A3A44, 0xFF),
            track: Rgba::hex(0x111116, 0x1A),
            focus_ring: Rgba::hex(0x18181D, 0xFF),
        }
    }

    pub fn resolve(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Black => Self::black(),
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Light => Self::light(),
            ThemeMode::System => {
                if system_uses_light_theme() {
                    Self::light()
                } else {
                    Self::black()
                }
            }
        }
    }
}

pub fn system_uses_light_theme() -> bool {
    let mut value: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    status.is_ok() && value == 1
}

#[allow(dead_code)]
pub fn prefers_reduced_motion() -> bool {
    let mut enabled: i32 = 1;
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut enabled as *mut i32 as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ok.is_ok() && enabled == 0
}
