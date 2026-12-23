//! QuickSearch-specific palette layered on top of `win_lite_core::theme`.

pub use win_lite_core::theme::{
    cached_custom_theme, derive_accent_colors, dwm_colors, dwm_window_config,
    is_theme_setting_change, load_shared_theme_from_path, load_shared_theme_preset,
    parse_apps_use_light_theme_dword, parse_colorization_argb, reload_custom_theme,
    save_shared_theme_preset, save_shared_theme_to_path, shared_theme_file_path, BackdropKind,
    CustomThemeConfig, DwmThemeColors, DwmWindowConfig, RgbColor, Rgba, ThemeMeta, ThemeMode,
    ThemePreset, DEFAULT_ACCENT_RGB, SQUIRCLE_N4, WINLITE_CONFIG_BROADCAST_MSG,
    WINLITE_THEME_BROADCAST_MSG,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuickSearchPalette {
    pub glass_tint: Rgba,
    pub glass_rim: Rgba,
    pub pill_bg: Rgba,
    pub pill_hover: Rgba,
    pub card: Rgba,
    pub hover: Rgba,
    pub selected: Rgba,
    pub hairline: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub accent: Rgba,
    pub accent_deep: Rgba,
    pub accent_border: Rgba,
    pub accent_soft_border: Rgba,
    pub scope_bg: Rgba,
    pub footer: Rgba,
    pub danger: Rgba,
    pub badge_bg: Rgba,
    pub tile_edit_bg: Rgba,
    pub scrollbar: Rgba,
    pub scrollbar_hover: Rgba,
    pub drag_ghost_bg: Rgba,
    pub avatar_text: Rgba,
    // Adaptive Liquid Glass surface, sheen, and specular rim tokens
    pub glass_top: Rgba,
    pub glass_bot: Rgba,
    pub spotlight_top: Rgba,
    pub spotlight_bot: Rgba,
    pub sheen_top: Rgba,
    pub rim_top: Rgba,
    pub rim_mid: Rgba,
    pub rim_bot: Rgba,
    pub card_top: Rgba,
    pub card_bot: Rgba,
    pub pill_top: Rgba,
    pub pill_bot: Rgba,
    pub selected_top: Rgba,
    pub selected_bot: Rgba,
    pub input_bg: Rgba,
}


impl QuickSearchPalette {
    pub fn from_system(mode: ThemeMode, base_accent: RgbColor) -> Self {
        Self::from_preset(ThemePreset::AdaptiveLiquidGlass, mode, base_accent)
    }

    pub fn from_preset(preset: ThemePreset, system_mode: ThemeMode, base_accent: RgbColor) -> Self {
        let mode = preset.effective_mode(system_mode);
        let (accent_rgb, deep_rgb) = derive_accent_colors(base_accent, mode);
        match preset {
            ThemePreset::AdaptiveLiquidGlass => Self::adaptive_liquid_glass(mode, accent_rgb, deep_rgb),
            ThemePreset::OriginalFluentMica => Self::original_fluent_mica(mode, accent_rgb, deep_rgb),
            ThemePreset::OledObsidian => Self::oled_obsidian(),
            ThemePreset::LinearDark => Self::linear_dark(),
            ThemePreset::VisionFrostedGlass => Self::vision_frosted_glass(mode),
            ThemePreset::CatppuccinMocha => Self::catppuccin_mocha(),
            ThemePreset::CatppuccinLatte => Self::catppuccin_latte(),
            ThemePreset::TokyoNight => Self::tokyo_night(),
            ThemePreset::Custom => Self::from_custom(&cached_custom_theme(), base_accent),
        }
    }

    fn from_custom(cfg: &CustomThemeConfig, system_accent: RgbColor) -> Self {
        let mode = cfg.effective_mode();
        let (accent_rgb, deep_rgb) =
            derive_accent_colors(cfg.resolved_accent(system_accent), mode);
        let base = RgbColor::from_hex(cfg.base_hex);
        let panel = RgbColor::from_hex(cfg.panel_hex);
        let op = cfg.clamped_opacity();
        let bot_op = (op + 0.08).clamp(0.10, 1.0);
        let pill_op = (op * 0.90).clamp(0.10, 1.0);
        match mode {
            ThemeMode::Dark => {
                let dark_bot = base.blend(RgbColor::new(0, 0, 0), 0.28);
                let rim_alpha = if op < 0.90 { 0.44 } else { 0.20 };
                Self {
                    glass_tint: Rgba::from_rgb(base, op),
                    glass_rim: Rgba::rgb_u8(255, 255, 255, rim_alpha * 0.68),
                    pill_bg: Rgba::from_rgb(dark_bot, pill_op),
                    pill_hover: Rgba::rgb_u8(255, 255, 255, 0.14),
                    card: Rgba::from_rgb(panel, (op * 0.72).clamp(0.12, 0.94)),
                    hover: Rgba::rgb_u8(255, 255, 255, 0.15),
                    selected: Rgba::from_rgb(accent_rgb, 0.26),
                    hairline: Rgba::rgb_u8(255, 255, 255, 0.14),
                    text: Rgba::hex_alpha(0xF7F9FC, 0.98),
                    muted: Rgba::hex_alpha(0xCBD5E8, 0.88),
                    accent: Rgba::from_rgb(accent_rgb, 1.0),
                    accent_deep: Rgba::from_rgb(deep_rgb, 1.0),
                    accent_border: Rgba::from_rgb(accent_rgb, 0.72),
                    accent_soft_border: Rgba::from_rgb(accent_rgb, 0.48),
                    scope_bg: Rgba::from_rgb(deep_rgb, 0.30),
                    footer: Rgba::from_rgb(dark_bot, op),
                    danger: Rgba::hex_alpha(0xFF453A, 0.92),
                    badge_bg: Rgba::from_rgb(panel, 0.86),
                    tile_edit_bg: Rgba::rgb_u8(255, 255, 255, 0.06),
                    scrollbar: Rgba::rgb_u8(255, 255, 255, 0.26),
                    scrollbar_hover: Rgba::rgb_u8(255, 255, 255, 0.46),
                    drag_ghost_bg: Rgba::from_rgb(panel, 0.88),
                    avatar_text: Rgba::hex_alpha(0xF7F9FC, 0.98),
                    glass_top: Rgba::from_rgb(base, op),
                    glass_bot: Rgba::from_rgb(dark_bot, bot_op),
                    spotlight_top: Rgba::from_rgb(panel.blend(base, 0.55), op),
                    spotlight_bot: Rgba::from_rgb(dark_bot, bot_op),
                    sheen_top: Rgba::rgb_u8(255, 255, 255, if op < 0.90 { 0.14 } else { 0.04 }),
                    rim_top: Rgba::rgb_u8(255, 255, 255, rim_alpha),
                    rim_mid: Rgba::rgb_u8(255, 255, 255, 0.16),
                    rim_bot: Rgba::rgb_u8(255, 255, 255, 0.06),
                    card_top: Rgba::from_rgb(panel, (op * 0.55).clamp(0.10, 0.92)),
                    card_bot: Rgba::from_rgb(base, (op * 0.40).clamp(0.06, 0.88)),
                    pill_top: Rgba::from_rgb(panel, pill_op),
                    pill_bot: Rgba::from_rgb(dark_bot, op),
                    selected_top: Rgba::from_rgb(accent_rgb, 0.32),
                    selected_bot: Rgba::from_rgb(deep_rgb, 0.20),
                    input_bg: Rgba::from_rgb(dark_bot, pill_op),
                }
            }
            ThemeMode::Light => {
                let light_bot = base.blend(RgbColor::new(210, 220, 236), 0.35);
                Self {
                    glass_tint: Rgba::from_rgb(base, op),
                    glass_rim: Rgba::hex_alpha(0xFFFFFF, 0.80),
                    pill_bg: Rgba::from_rgb(RgbColor::new(255, 255, 255), pill_op),
                    pill_hover: Rgba::hex_alpha(0xFFFFFF, 0.72),
                    card: Rgba::from_rgb(panel, (op * 0.65).clamp(0.18, 0.94)),
                    hover: Rgba::hex_alpha(0x141C2B, 0.08),
                    selected: Rgba::from_rgb(accent_rgb, 0.22),
                    hairline: Rgba::hex_alpha(0x141C2B, 0.14),
                    text: Rgba::hex_alpha(0x11151E, 0.97),
                    muted: Rgba::hex_alpha(0x3B4457, 0.88),
                    accent: Rgba::from_rgb(accent_rgb, 1.0),
                    accent_deep: Rgba::from_rgb(deep_rgb, 1.0),
                    accent_border: Rgba::from_rgb(accent_rgb, 0.68),
                    accent_soft_border: Rgba::from_rgb(accent_rgb, 0.46),
                    scope_bg: Rgba::from_rgb(accent_rgb, 0.18),
                    footer: Rgba::from_rgb(light_bot, op),
                    danger: Rgba::hex_alpha(0xD8302A, 0.94),
                    badge_bg: Rgba::from_rgb(panel, 0.86),
                    tile_edit_bg: Rgba::hex_alpha(0xFFFFFF, 0.32),
                    scrollbar: Rgba::hex_alpha(0x141C2B, 0.26),
                    scrollbar_hover: Rgba::hex_alpha(0x141C2B, 0.46),
                    drag_ghost_bg: Rgba::from_rgb(base, 0.90),
                    avatar_text: Rgba::rgb_u8(255, 255, 255, 0.98),
                    glass_top: Rgba::from_rgb(base, op),
                    glass_bot: Rgba::from_rgb(light_bot, bot_op),
                    spotlight_top: Rgba::from_rgb(base, op),
                    spotlight_bot: Rgba::from_rgb(light_bot, bot_op),
                    sheen_top: Rgba::hex_alpha(0xFFFFFF, if op < 0.90 { 0.48 } else { 0.22 }),
                    rim_top: Rgba::hex_alpha(0xFFFFFF, 0.88),
                    rim_mid: Rgba::hex_alpha(0xFFFFFF, 0.46),
                    rim_bot: Rgba::hex_alpha(0x141C2B, 0.14),
                    card_top: Rgba::hex_alpha(0xFFFFFF, (op * 0.65).clamp(0.28, 0.92)),
                    card_bot: Rgba::from_rgb(panel, (op * 0.48).clamp(0.18, 0.86)),
                    pill_top: Rgba::hex_alpha(0xFFFFFF, (op * 0.85).clamp(0.32, 0.94)),
                    pill_bot: Rgba::from_rgb(panel, (op * 0.70).clamp(0.24, 0.90)),
                    selected_top: Rgba::from_rgb(accent_rgb, 0.26),
                    selected_bot: Rgba::from_rgb(deep_rgb, 0.16),
                    input_bg: Rgba::hex_alpha(0xFFFFFF, (op * 0.80).clamp(0.28, 0.92)),
                }
            }
        }
    }

    fn adaptive_liquid_glass(mode: ThemeMode, accent_rgb: RgbColor, deep_rgb: RgbColor) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                glass_tint: Rgba::hex_alpha(0x121826, 0.36),
                glass_rim: Rgba::rgb_u8(255, 255, 255, 0.30),
                pill_bg: Rgba::hex_alpha(0x0B0F18, 0.32),
                pill_hover: Rgba::rgb_u8(255, 255, 255, 0.14),
                card: Rgba::rgb_u8(255, 255, 255, 0.08),
                hover: Rgba::rgb_u8(255, 255, 255, 0.15),
                selected: Rgba::from_rgb(accent_rgb, 0.26),
                hairline: Rgba::rgb_u8(255, 255, 255, 0.14),
                text: Rgba::hex_alpha(0xF7F9FC, 0.98),
                muted: Rgba::hex_alpha(0xCBD5E8, 0.88),
                accent: Rgba::from_rgb(accent_rgb, 1.0),
                accent_deep: Rgba::from_rgb(deep_rgb, 1.0),
                accent_border: Rgba::from_rgb(accent_rgb, 0.72),
                accent_soft_border: Rgba::from_rgb(accent_rgb, 0.48),
                scope_bg: Rgba::from_rgb(deep_rgb, 0.30),
                footer: Rgba::hex_alpha(0x090D16, 0.36),
                danger: Rgba::hex_alpha(0xFF453A, 0.92),
                badge_bg: Rgba::rgb_u8(34, 38, 48, 0.82),
                tile_edit_bg: Rgba::rgb_u8(255, 255, 255, 0.05),
                scrollbar: Rgba::rgb_u8(255, 255, 255, 0.26),
                scrollbar_hover: Rgba::rgb_u8(255, 255, 255, 0.46),
                drag_ghost_bg: Rgba::hex_alpha(0x161B26, 0.84),
                avatar_text: Rgba::hex_alpha(0xF7F9FC, 0.98),
                glass_top: Rgba::hex_alpha(0x121826, 0.36),
                glass_bot: Rgba::hex_alpha(0x0A0E17, 0.44),
                spotlight_top: Rgba::hex_alpha(0x141B2B, 0.38),
                spotlight_bot: Rgba::hex_alpha(0x0B0F1A, 0.46),
                sheen_top: Rgba::rgb_u8(255, 255, 255, 0.14),
                rim_top: Rgba::rgb_u8(255, 255, 255, 0.46),
                rim_mid: Rgba::rgb_u8(255, 255, 255, 0.16),
                rim_bot: Rgba::rgb_u8(255, 255, 255, 0.06),
                card_top: Rgba::rgb_u8(255, 255, 255, 0.10),
                card_bot: Rgba::rgb_u8(255, 255, 255, 0.04),
                pill_top: Rgba::hex_alpha(0x161D2B, 0.34),
                pill_bot: Rgba::hex_alpha(0x0B0E16, 0.42),
                selected_top: Rgba::from_rgb(accent_rgb, 0.32),
                selected_bot: Rgba::from_rgb(deep_rgb, 0.20),
                input_bg: Rgba::hex_alpha(0x080B10, 0.32),
            },
            ThemeMode::Light => Self {
                glass_tint: Rgba::hex_alpha(0xF6F9FF, 0.48),
                glass_rim: Rgba::hex_alpha(0xFFFFFF, 0.80),
                pill_bg: Rgba::hex_alpha(0xFFFFFF, 0.44),
                pill_hover: Rgba::hex_alpha(0xFFFFFF, 0.68),
                card: Rgba::hex_alpha(0xFFFFFF, 0.38),
                hover: Rgba::hex_alpha(0xFFFFFF, 0.68),
                selected: Rgba::from_rgb(accent_rgb, 0.22),
                hairline: Rgba::hex_alpha(0x141C2B, 0.13),
                text: Rgba::hex_alpha(0x11151E, 0.97),
                muted: Rgba::hex_alpha(0x3B4457, 0.88),
                accent: Rgba::from_rgb(accent_rgb, 1.0),
                accent_deep: Rgba::from_rgb(deep_rgb, 1.0),
                accent_border: Rgba::from_rgb(accent_rgb, 0.68),
                accent_soft_border: Rgba::from_rgb(accent_rgb, 0.46),
                scope_bg: Rgba::from_rgb(accent_rgb, 0.18),
                footer: Rgba::hex_alpha(0xE8EEF7, 0.44),
                danger: Rgba::hex_alpha(0xD8302A, 0.94),
                badge_bg: Rgba::hex_alpha(0xEDF2FA, 0.84),
                tile_edit_bg: Rgba::hex_alpha(0xFFFFFF, 0.30),
                scrollbar: Rgba::hex_alpha(0x141C2B, 0.26),
                scrollbar_hover: Rgba::hex_alpha(0x141C2B, 0.46),
                drag_ghost_bg: Rgba::hex_alpha(0xF8FAFE, 0.88),
                avatar_text: Rgba::rgb_u8(255, 255, 255, 0.98),
                glass_top: Rgba::hex_alpha(0xF6F9FF, 0.46),
                glass_bot: Rgba::hex_alpha(0xE8EFFA, 0.56),
                spotlight_top: Rgba::hex_alpha(0xFFFFFF, 0.48),
                spotlight_bot: Rgba::hex_alpha(0xEEF3FB, 0.56),
                sheen_top: Rgba::hex_alpha(0xFFFFFF, 0.48),
                rim_top: Rgba::hex_alpha(0xFFFFFF, 0.88),
                rim_mid: Rgba::hex_alpha(0xFFFFFF, 0.46),
                rim_bot: Rgba::hex_alpha(0x141C2B, 0.14),
                card_top: Rgba::hex_alpha(0xFFFFFF, 0.44),
                card_bot: Rgba::hex_alpha(0xF4F7FC, 0.28),
                pill_top: Rgba::hex_alpha(0xFFFFFF, 0.48),
                pill_bot: Rgba::hex_alpha(0xEFF3FA, 0.36),
                selected_top: Rgba::from_rgb(accent_rgb, 0.26),
                selected_bot: Rgba::from_rgb(deep_rgb, 0.16),
                input_bg: Rgba::hex_alpha(0xFFFFFF, 0.44),
            },
        }
    }

    fn original_fluent_mica(mode: ThemeMode, accent_rgb: RgbColor, deep_rgb: RgbColor) -> Self {
        match mode {
            ThemeMode::Dark => {
                let rim = Rgba::rgb_u8(255, 255, 255, 0.12);
                let base = Rgba::hex_alpha(0x1C1818, 0.84);
                let card = Rgba::hex_alpha(0x2A2726, 0.88);
                Self {
                    glass_tint: base,
                    glass_rim: rim,
                    pill_bg: Rgba::hex_alpha(0x282423, 0.88),
                    pill_hover: Rgba::rgb_u8(255, 255, 255, 0.10),
                    card,
                    hover: Rgba::rgb_u8(255, 255, 255, 0.10),
                    selected: Rgba::from_rgb(accent_rgb, 0.25),
                    hairline: rim,
                    text: Rgba::hex_alpha(0xF5F5F5, 0.97),
                    muted: Rgba::hex_alpha(0xB8B5B2, 0.88),
                    accent: Rgba::from_rgb(accent_rgb, 1.0),
                    accent_deep: Rgba::from_rgb(deep_rgb, 1.0),
                    accent_border: Rgba::from_rgb(accent_rgb, 0.68),
                    accent_soft_border: Rgba::from_rgb(accent_rgb, 0.46),
                    scope_bg: Rgba::from_rgb(deep_rgb, 0.30),
                    footer: Rgba::hex_alpha(0x171413, 0.86),
                    danger: Rgba::hex_alpha(0xF87171, 0.94),
                    badge_bg: Rgba::hex_alpha(0x2C2827, 0.92),
                    tile_edit_bg: Rgba::rgb_u8(255, 255, 255, 0.05),
                    scrollbar: Rgba::rgb_u8(255, 255, 255, 0.24),
                    scrollbar_hover: Rgba::rgb_u8(255, 255, 255, 0.44),
                    drag_ghost_bg: Rgba::hex_alpha(0x221F1E, 0.94),
                    avatar_text: Rgba::hex_alpha(0xF7F9FC, 0.98),
                    glass_top: base,
                    glass_bot: base,
                    spotlight_top: base,
                    spotlight_bot: base,
                    sheen_top: Rgba::rgb_u8(255, 255, 255, 0.0),
                    rim_top: rim,
                    rim_mid: rim,
                    rim_bot: rim,
                    card_top: card,
                    card_bot: card,
                    pill_top: card,
                    pill_bot: card,
                    selected_top: Rgba::from_rgb(accent_rgb, 0.26),
                    selected_bot: Rgba::from_rgb(accent_rgb, 0.26),
                    input_bg: Rgba::hex_alpha(0x141211, 0.90),
                }
            }
            ThemeMode::Light => {
                let rim = Rgba::rgb_u8(0, 0, 0, 0.09);
                let base = Rgba::hex_alpha(0xF3F3F3, 0.88);
                let card = Rgba::hex_alpha(0xFFFFFF, 0.92);
                Self {
                    glass_tint: base,
                    glass_rim: rim,
                    pill_bg: Rgba::hex_alpha(0xECECEC, 0.90),
                    pill_hover: Rgba::rgb_u8(0, 0, 0, 0.06),
                    card,
                    hover: Rgba::rgb_u8(0, 0, 0, 0.06),
                    selected: Rgba::from_rgb(accent_rgb, 0.18),
                    hairline: rim,
                    text: Rgba::hex_alpha(0x1A1A1A, 0.96),
                    muted: Rgba::hex_alpha(0x5C5C5C, 0.88),
                    accent: Rgba::from_rgb(accent_rgb, 1.0),
                    accent_deep: Rgba::from_rgb(deep_rgb, 1.0),
                    accent_border: Rgba::from_rgb(accent_rgb, 0.68),
                    accent_soft_border: Rgba::from_rgb(accent_rgb, 0.46),
                    scope_bg: Rgba::from_rgb(accent_rgb, 0.18),
                    footer: Rgba::hex_alpha(0xEAEAEA, 0.90),
                    danger: Rgba::hex_alpha(0xC42B1C, 0.94),
                    badge_bg: Rgba::hex_alpha(0xEBEBEB, 0.92),
                    tile_edit_bg: Rgba::rgb_u8(0, 0, 0, 0.04),
                    scrollbar: Rgba::rgb_u8(0, 0, 0, 0.24),
                    scrollbar_hover: Rgba::rgb_u8(0, 0, 0, 0.42),
                    drag_ghost_bg: Rgba::hex_alpha(0xF8F8F8, 0.95),
                    avatar_text: Rgba::rgb_u8(255, 255, 255, 0.98),
                    glass_top: base,
                    glass_bot: base,
                    spotlight_top: base,
                    spotlight_bot: base,
                    sheen_top: Rgba::rgb_u8(255, 255, 255, 0.0),
                    rim_top: rim,
                    rim_mid: rim,
                    rim_bot: rim,
                    card_top: card,
                    card_bot: card,
                    pill_top: card,
                    pill_bot: card,
                    selected_top: Rgba::from_rgb(accent_rgb, 0.18),
                    selected_bot: Rgba::from_rgb(accent_rgb, 0.18),
                    input_bg: Rgba::hex_alpha(0xFFFFFF, 0.94),
                }
            }
        }
    }

    fn oled_obsidian() -> Self {
        let accent = RgbColor::from_hex(0x38BDF8);
        let deep = RgbColor::from_hex(0x0284C7);
        let rim = Rgba::hex_alpha(0x27272A, 1.0);
        let base = Rgba::hex_alpha(0x000000, 1.0);
        let card = Rgba::hex_alpha(0x0C0C0F, 1.0);
        Self {
            glass_tint: base,
            glass_rim: rim,
            pill_bg: Rgba::hex_alpha(0x111114, 1.0),
            pill_hover: Rgba::hex_alpha(0x1A1A20, 1.0),
            card,
            hover: Rgba::hex_alpha(0x18181D, 1.0),
            selected: Rgba::from_rgb(accent, 0.22),
            hairline: rim,
            text: Rgba::hex_alpha(0xFAFAFA, 1.0),
            muted: Rgba::hex_alpha(0xA1A1AA, 1.0),
            accent: Rgba::from_rgb(accent, 1.0),
            accent_deep: Rgba::from_rgb(deep, 1.0),
            accent_border: Rgba::from_rgb(accent, 0.72),
            accent_soft_border: Rgba::from_rgb(accent, 0.48),
            scope_bg: Rgba::from_rgb(deep, 0.30),
            footer: Rgba::hex_alpha(0x060608, 1.0),
            danger: Rgba::hex_alpha(0xEF4444, 1.0),
            badge_bg: Rgba::hex_alpha(0x18181D, 1.0),
            tile_edit_bg: Rgba::hex_alpha(0x111114, 1.0),
            scrollbar: Rgba::hex_alpha(0x3F3F46, 1.0),
            scrollbar_hover: Rgba::hex_alpha(0x52525B, 1.0),
            drag_ghost_bg: Rgba::hex_alpha(0x0B0B0E, 0.96),
            avatar_text: Rgba::hex_alpha(0xFAFAFA, 1.0),
            glass_top: base,
            glass_bot: base,
            spotlight_top: base,
            spotlight_bot: base,
            sheen_top: Rgba::rgb_u8(255, 255, 255, 0.0),
            rim_top: rim,
            rim_mid: rim,
            rim_bot: rim,
            card_top: card,
            card_bot: card,
            pill_top: Rgba::hex_alpha(0x111114, 1.0),
            pill_bot: Rgba::hex_alpha(0x111114, 1.0),
            selected_top: Rgba::from_rgb(accent, 0.24),
            selected_bot: Rgba::from_rgb(accent, 0.24),
            input_bg: Rgba::hex_alpha(0x09090B, 1.0),
        }
    }

    fn linear_dark() -> Self {
        let accent = RgbColor::from_hex(0x6366F1);
        let deep = RgbColor::from_hex(0x4F46E5);
        let rim = Rgba::rgb_u8(255, 255, 255, 0.09);
        let base = Rgba::hex_alpha(0x0D1017, 1.0);
        let card = Rgba::hex_alpha(0x171B26, 1.0);
        Self {
            glass_tint: base,
            glass_rim: rim,
            pill_bg: card,
            pill_hover: Rgba::hex_alpha(0x1F2536, 1.0),
            card,
            hover: Rgba::hex_alpha(0x1F2536, 1.0),
            selected: Rgba::from_rgb(accent, 0.24),
            hairline: rim,
            text: Rgba::hex_alpha(0xF1F5F9, 1.0),
            muted: Rgba::hex_alpha(0x94A3B8, 1.0),
            accent: Rgba::from_rgb(accent, 1.0),
            accent_deep: Rgba::from_rgb(deep, 1.0),
            accent_border: Rgba::from_rgb(accent, 0.72),
            accent_soft_border: Rgba::from_rgb(accent, 0.48),
            scope_bg: Rgba::from_rgb(deep, 0.30),
            footer: Rgba::hex_alpha(0x0A0C12, 1.0),
            danger: Rgba::hex_alpha(0xF43F5E, 1.0),
            badge_bg: Rgba::hex_alpha(0x1E2433, 1.0),
            tile_edit_bg: Rgba::hex_alpha(0x131722, 1.0),
            scrollbar: Rgba::hex_alpha(0x334155, 1.0),
            scrollbar_hover: Rgba::hex_alpha(0x475569, 1.0),
            drag_ghost_bg: Rgba::hex_alpha(0x131722, 0.96),
            avatar_text: Rgba::hex_alpha(0xF8FAFC, 1.0),
            glass_top: base,
            glass_bot: base,
            spotlight_top: base,
            spotlight_bot: base,
            sheen_top: Rgba::rgb_u8(255, 255, 255, 0.0),
            rim_top: rim,
            rim_mid: rim,
            rim_bot: rim,
            card_top: card,
            card_bot: card,
            pill_top: card,
            pill_bot: card,
            selected_top: Rgba::from_rgb(accent, 0.26),
            selected_bot: Rgba::from_rgb(accent, 0.26),
            input_bg: Rgba::hex_alpha(0x0A0C12, 1.0),
        }
    }

    fn vision_frosted_glass(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => {
                let accent = RgbColor::from_hex(0x60A5FA);
                let deep = RgbColor::from_hex(0x2563EB);
                Self {
                    glass_tint: Rgba::hex_alpha(0x1E2638, 0.28),
                    glass_rim: Rgba::rgb_u8(255, 255, 255, 0.40),
                    pill_bg: Rgba::rgb_u8(255, 255, 255, 0.14),
                    pill_hover: Rgba::rgb_u8(255, 255, 255, 0.22),
                    card: Rgba::rgb_u8(255, 255, 255, 0.10),
                    hover: Rgba::rgb_u8(255, 255, 255, 0.19),
                    selected: Rgba::from_rgb(accent, 0.28),
                    hairline: Rgba::rgb_u8(255, 255, 255, 0.18),
                    text: Rgba::hex_alpha(0xF8FAFC, 0.98),
                    muted: Rgba::hex_alpha(0xCBD5E1, 0.90),
                    accent: Rgba::from_rgb(accent, 1.0),
                    accent_deep: Rgba::from_rgb(deep, 1.0),
                    accent_border: Rgba::from_rgb(accent, 0.74),
                    accent_soft_border: Rgba::from_rgb(accent, 0.50),
                    scope_bg: Rgba::from_rgb(deep, 0.32),
                    footer: Rgba::hex_alpha(0x151B28, 0.34),
                    danger: Rgba::hex_alpha(0xFB7185, 1.0),
                    badge_bg: Rgba::rgb_u8(255, 255, 255, 0.16),
                    tile_edit_bg: Rgba::rgb_u8(255, 255, 255, 0.08),
                    scrollbar: Rgba::rgb_u8(255, 255, 255, 0.32),
                    scrollbar_hover: Rgba::rgb_u8(255, 255, 255, 0.52),
                    drag_ghost_bg: Rgba::hex_alpha(0x1D2536, 0.86),
                    avatar_text: Rgba::hex_alpha(0xF8FAFC, 1.0),
                    glass_top: Rgba::hex_alpha(0x222C40, 0.28),
                    glass_bot: Rgba::hex_alpha(0x141A26, 0.38),
                    spotlight_top: Rgba::hex_alpha(0x242F44, 0.26),
                    spotlight_bot: Rgba::hex_alpha(0x161D2B, 0.36),
                    sheen_top: Rgba::rgb_u8(255, 255, 255, 0.24),
                    rim_top: Rgba::rgb_u8(255, 255, 255, 0.56),
                    rim_mid: Rgba::rgb_u8(255, 255, 255, 0.22),
                    rim_bot: Rgba::rgb_u8(255, 255, 255, 0.08),
                    card_top: Rgba::rgb_u8(255, 255, 255, 0.13),
                    card_bot: Rgba::rgb_u8(255, 255, 255, 0.05),
                    pill_top: Rgba::rgb_u8(255, 255, 255, 0.18),
                    pill_bot: Rgba::rgb_u8(255, 255, 255, 0.08),
                    selected_top: Rgba::from_rgb(accent, 0.36),
                    selected_bot: Rgba::from_rgb(deep, 0.24),
                    input_bg: Rgba::hex_alpha(0x0E131D, 0.30),
                }
            }
            ThemeMode::Light => {
                let accent = RgbColor::from_hex(0x0A84FF);
                let deep = RgbColor::from_hex(0x0066CC);
                Self {
                    glass_tint: Rgba::hex_alpha(0xFFFFFF, 0.50),
                    glass_rim: Rgba::hex_alpha(0xFFFFFF, 0.88),
                    pill_bg: Rgba::hex_alpha(0xFFFFFF, 0.60),
                    pill_hover: Rgba::hex_alpha(0xFFFFFF, 0.86),
                    card: Rgba::hex_alpha(0xFFFFFF, 0.64),
                    hover: Rgba::hex_alpha(0xFFFFFF, 0.86),
                    selected: Rgba::from_rgb(accent, 0.20),
                    hairline: Rgba::hex_alpha(0x141C2B, 0.12),
                    text: Rgba::hex_alpha(0x0F172A, 0.96),
                    muted: Rgba::hex_alpha(0x475569, 0.88),
                    accent: Rgba::from_rgb(accent, 1.0),
                    accent_deep: Rgba::from_rgb(deep, 1.0),
                    accent_border: Rgba::from_rgb(accent, 0.70),
                    accent_soft_border: Rgba::from_rgb(accent, 0.48),
                    scope_bg: Rgba::from_rgb(accent, 0.18),
                    footer: Rgba::hex_alpha(0xF1F5FC, 0.50),
                    danger: Rgba::hex_alpha(0xE11D48, 1.0),
                    badge_bg: Rgba::hex_alpha(0xFFFFFF, 0.76),
                    tile_edit_bg: Rgba::hex_alpha(0xFFFFFF, 0.42),
                    scrollbar: Rgba::hex_alpha(0x141C2B, 0.26),
                    scrollbar_hover: Rgba::hex_alpha(0x141C2B, 0.46),
                    drag_ghost_bg: Rgba::hex_alpha(0xFFFFFF, 0.90),
                    avatar_text: Rgba::rgb_u8(255, 255, 255, 0.98),
                    glass_top: Rgba::hex_alpha(0xFFFFFF, 0.50),
                    glass_bot: Rgba::hex_alpha(0xEEF4FC, 0.60),
                    spotlight_top: Rgba::hex_alpha(0xFFFFFF, 0.48),
                    spotlight_bot: Rgba::hex_alpha(0xF1F6FD, 0.58),
                    sheen_top: Rgba::hex_alpha(0xFFFFFF, 0.68),
                    rim_top: Rgba::hex_alpha(0xFFFFFF, 0.95),
                    rim_mid: Rgba::hex_alpha(0xFFFFFF, 0.54),
                    rim_bot: Rgba::hex_alpha(0x141C2B, 0.14),
                    card_top: Rgba::hex_alpha(0xFFFFFF, 0.72),
                    card_bot: Rgba::hex_alpha(0xF4F7FC, 0.50),
                    pill_top: Rgba::hex_alpha(0xFFFFFF, 0.74),
                    pill_bot: Rgba::hex_alpha(0xEFF3FA, 0.58),
                    selected_top: Rgba::from_rgb(accent, 0.24),
                    selected_bot: Rgba::from_rgb(deep, 0.15),
                    input_bg: Rgba::hex_alpha(0xFFFFFF, 0.60),
                }
            }
        }
    }

    fn catppuccin_mocha() -> Self {
        let accent = RgbColor::from_hex(0xCBA6F7);
        let deep = RgbColor::from_hex(0xB4BEFE);
        let rim = Rgba::hex_alpha(0x45475A, 0.92);
        let base = Rgba::hex_alpha(0x1E1E2E, 0.88);
        let surface0 = Rgba::hex_alpha(0x313244, 0.92);
        Self {
            glass_tint: base,
            glass_rim: rim,
            pill_bg: surface0,
            pill_hover: Rgba::hex_alpha(0x45475A, 0.94),
            card: surface0,
            hover: Rgba::hex_alpha(0x45475A, 0.94),
            selected: Rgba::from_rgb(accent, 0.24),
            hairline: rim,
            text: Rgba::hex_alpha(0xCDD6F4, 1.0),
            muted: Rgba::hex_alpha(0xA6ADC8, 1.0),
            accent: Rgba::from_rgb(accent, 1.0),
            accent_deep: Rgba::from_rgb(deep, 1.0),
            accent_border: Rgba::from_rgb(accent, 0.74),
            accent_soft_border: Rgba::from_rgb(accent, 0.48),
            scope_bg: Rgba::from_rgb(deep, 0.26),
            footer: Rgba::hex_alpha(0x181825, 0.90),
            danger: Rgba::hex_alpha(0xF38BA8, 1.0),
            badge_bg: surface0,
            tile_edit_bg: Rgba::hex_alpha(0x181825, 0.86),
            scrollbar: Rgba::hex_alpha(0x585B70, 0.90),
            scrollbar_hover: Rgba::hex_alpha(0x6C7086, 0.95),
            drag_ghost_bg: Rgba::hex_alpha(0x1E1E2E, 0.96),
            avatar_text: Rgba::hex_alpha(0x1E1E2E, 1.0),
            glass_top: base,
            glass_bot: base,
            spotlight_top: base,
            spotlight_bot: base,
            sheen_top: Rgba::rgb_u8(255, 255, 255, 0.0),
            rim_top: rim,
            rim_mid: rim,
            rim_bot: rim,
            card_top: surface0,
            card_bot: surface0,
            pill_top: surface0,
            pill_bot: surface0,
            selected_top: Rgba::from_rgb(accent, 0.25),
            selected_bot: Rgba::from_rgb(accent, 0.25),
            input_bg: Rgba::hex_alpha(0x11111B, 0.86),
        }
    }

    fn catppuccin_latte() -> Self {
        let accent = RgbColor::from_hex(0x8839EF);
        let deep = RgbColor::from_hex(0x7287FD);
        let rim = Rgba::hex_alpha(0xBCC0CC, 0.85);
        let base = Rgba::hex_alpha(0xEFF1F5, 0.90);
        let card = Rgba::hex_alpha(0xFFFFFF, 0.88);
        Self {
            glass_tint: base,
            glass_rim: rim,
            pill_bg: Rgba::hex_alpha(0xCCD0DA, 0.90),
            pill_hover: Rgba::hex_alpha(0xBCC0CC, 0.92),
            card,
            hover: Rgba::hex_alpha(0xCCD0DA, 0.90),
            selected: Rgba::from_rgb(accent, 0.18),
            hairline: rim,
            text: Rgba::hex_alpha(0x4C4F69, 1.0),
            muted: Rgba::hex_alpha(0x6C6F85, 1.0),
            accent: Rgba::from_rgb(accent, 1.0),
            accent_deep: Rgba::from_rgb(deep, 1.0),
            accent_border: Rgba::from_rgb(accent, 0.72),
            accent_soft_border: Rgba::from_rgb(accent, 0.46),
            scope_bg: Rgba::from_rgb(accent, 0.16),
            footer: Rgba::hex_alpha(0xE6E9EF, 0.90),
            danger: Rgba::hex_alpha(0xD20F39, 1.0),
            badge_bg: Rgba::hex_alpha(0xDCE0E8, 0.92),
            tile_edit_bg: Rgba::hex_alpha(0xE6E9EF, 0.84),
            scrollbar: Rgba::hex_alpha(0x9CA0B0, 0.85),
            scrollbar_hover: Rgba::hex_alpha(0x7C7F93, 0.92),
            drag_ghost_bg: Rgba::hex_alpha(0xEFF1F5, 0.96),
            avatar_text: Rgba::rgb_u8(255, 255, 255, 0.98),
            glass_top: base,
            glass_bot: base,
            spotlight_top: base,
            spotlight_bot: base,
            sheen_top: Rgba::rgb_u8(255, 255, 255, 0.0),
            rim_top: rim,
            rim_mid: rim,
            rim_bot: rim,
            card_top: card,
            card_bot: card,
            pill_top: card,
            pill_bot: card,
            selected_top: Rgba::from_rgb(accent, 0.18),
            selected_bot: Rgba::from_rgb(accent, 0.18),
            input_bg: card,
        }
    }

    fn tokyo_night() -> Self {
        let accent = RgbColor::from_hex(0x7AA2F7);
        let deep = RgbColor::from_hex(0x3D59A1);
        let rim = Rgba::hex_alpha(0x414868, 0.78);
        let bg = Rgba::hex_alpha(0x1A1B26, 0.88);
        let card = Rgba::hex_alpha(0x24283B, 0.92);
        Self {
            glass_tint: bg,
            glass_rim: rim,
            pill_bg: card,
            pill_hover: Rgba::hex_alpha(0x292E42, 0.95),
            card,
            hover: Rgba::hex_alpha(0x292E42, 0.95),
            selected: Rgba::from_rgb(accent, 0.25),
            hairline: rim,
            text: Rgba::hex_alpha(0xC0CAF5, 1.0),
            muted: Rgba::hex_alpha(0x787C99, 1.0),
            accent: Rgba::from_rgb(accent, 1.0),
            accent_deep: Rgba::from_rgb(deep, 1.0),
            accent_border: Rgba::from_rgb(accent, 0.74),
            accent_soft_border: Rgba::from_rgb(accent, 0.48),
            scope_bg: Rgba::from_rgb(deep, 0.34),
            footer: Rgba::hex_alpha(0x16161E, 0.90),
            danger: Rgba::hex_alpha(0xF7768E, 1.0),
            badge_bg: card,
            tile_edit_bg: Rgba::hex_alpha(0x16161E, 0.86),
            scrollbar: Rgba::hex_alpha(0x414868, 0.90),
            scrollbar_hover: Rgba::hex_alpha(0x565F89, 0.95),
            drag_ghost_bg: Rgba::hex_alpha(0x1A1B26, 0.96),
            avatar_text: Rgba::hex_alpha(0xF8FAFC, 1.0),
            glass_top: bg,
            glass_bot: bg,
            spotlight_top: bg,
            spotlight_bot: bg,
            sheen_top: Rgba::rgb_u8(255, 255, 255, 0.0),
            rim_top: rim,
            rim_mid: rim,
            rim_bot: rim,
            card_top: card,
            card_bot: card,
            pill_top: card,
            pill_bot: card,
            selected_top: Rgba::from_rgb(accent, 0.26),
            selected_bot: Rgba::from_rgb(accent, 0.26),
            input_bg: Rgba::hex_alpha(0x16161E, 0.86),
        }
    }
}

#[cfg(windows)]

#[cfg(windows)]
pub mod win {
    use super::{QuickSearchPalette, ThemeMode};
    pub use win_lite_core::theme::win::{
        apply_native_menu_theme, broadcast_config_changed, broadcast_theme_changed,
        init_native_menu_theme, read_dwm_accent_color, read_effective_system_mode,
    };

    /// Reads the current system theme mode and accent color and constructs `QuickSearchPalette`.
    pub fn read_system_palette() -> (ThemeMode, QuickSearchPalette) {
        let mode = read_effective_system_mode();
        let accent = read_dwm_accent_color();
        (mode, QuickSearchPalette::from_system(mode, accent))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_apps_use_light_theme_dword() {
        assert_eq!(parse_apps_use_light_theme_dword(Some(0)), ThemeMode::Dark);
        assert_eq!(parse_apps_use_light_theme_dword(Some(1)), ThemeMode::Light);
        assert_eq!(parse_apps_use_light_theme_dword(None), ThemeMode::Dark);
    }

    #[test]
    fn parses_dwm_colorization_argb() {
        assert_eq!(
            parse_colorization_argb(0xC400_78D4),
            RgbColor::new(0x00, 0x78, 0xD4)
        );
        assert_eq!(
            parse_colorization_argb(0xFF87_64B8),
            RgbColor::new(0x87, 0x64, 0xB8)
        );
    }

    #[test]
    fn accent_derivation_maintains_contrast_in_both_modes() {
        let dark_base = RgbColor::from_hex(0x0078D4);
        let (dark_accent, dark_deep) = derive_accent_colors(dark_base, ThemeMode::Dark);
        assert!(dark_accent.relative_luminance() > dark_base.relative_luminance());
        assert_eq!(dark_deep, dark_base);

        let bright_base = RgbColor::from_hex(0xA6E3FF);
        let (light_accent, light_deep) = derive_accent_colors(bright_base, ThemeMode::Light);
        assert!(light_accent.relative_luminance() < bright_base.relative_luminance());
        assert!(light_deep.relative_luminance() <= light_accent.relative_luminance());
    }

    #[test]
    fn palettes_adapt_surface_and_text_for_light_and_dark() {
        let accent = RgbColor::from_hex(0x0078D4);
        let dark = QuickSearchPalette::from_system(ThemeMode::Dark, accent);
        let light = QuickSearchPalette::from_system(ThemeMode::Light, accent);

        assert!(dark.glass_tint.r < 0.2 && dark.text.r > 0.8);
        assert!(light.glass_tint.r > 0.8 && light.text.r < 0.2);
        assert!(dark.spotlight_top.r < 0.2 && light.spotlight_top.r > 0.85);
        assert!(dark.rim_top.a > dark.rim_bot.a);
        assert!(light.rim_top.a > light.rim_bot.a);
        // Avatar initials always remain bright white on top of the accent badge.
        assert!(light.avatar_text.r > 0.9 && dark.avatar_text.r > 0.9);
    }

    #[test]
    fn squircle_lut_satisfies_superellipse_n4() {
        for &(dx, dy) in &SQUIRCLE_N4 {
            let u = 1.0 - dx;
            let v = 1.0 - dy;
            let norm = u.powi(4) + v.powi(4);
            assert!(
                (norm - 1.0).abs() < 0.015,
                "SQUIRCLE_N4 point ({dx}, {dy}) deviated: {norm}"
            );
        }
    }

    #[test]
    fn setting_change_filter_matches_theme_sections() {
        assert!(is_theme_setting_change(None));
        assert!(is_theme_setting_change(Some("")));
        assert!(is_theme_setting_change(Some("ImmersiveColorSet")));
        assert!(is_theme_setting_change(Some("immersivecolorset")));
        assert!(is_theme_setting_change(Some("WindowsThemeElement")));
        assert!(!is_theme_setting_change(Some("Environment")));
        assert!(!is_theme_setting_change(Some("TraySettings")));
    }

    #[test]
    fn all_presets_roundtrip_and_maintain_contrast() {
        assert_eq!(ThemePreset::ALL.len(), 9);
        let accent = RgbColor::from_hex(0x0078D4);
        for &preset in ThemePreset::ALL {
            assert_eq!(ThemePreset::parse(preset.as_str()), preset);
            for sys_mode in [ThemeMode::Dark, ThemeMode::Light] {
                let pal = QuickSearchPalette::from_preset(preset, sys_mode, accent);
                match preset.effective_mode(sys_mode) {
                    ThemeMode::Dark => assert!(pal.text.r > pal.glass_top.r + 0.35),
                    ThemeMode::Light => assert!(pal.glass_top.r > pal.text.r + 0.35),
                }
            }
        }
    }
}
