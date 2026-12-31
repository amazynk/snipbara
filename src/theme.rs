//! Colors of the window. Everything drawn on a capture keeps its own.

/// Red, green, blue and alpha.
pub type Color = u32;

#[derive(Clone, Copy, PartialEq)]
pub struct Theme {
    pub dark: bool,
    /// Toolbars and panels.
    pub bar: Color,
    /// Around the picture.
    pub canvas: Color,
    /// Menus, tips and the selected part of a switch.
    pub raised: Color,
    pub ink: Color,
    /// Less important text and idle icons.
    pub sub: Color,
    pub faint: Color,
    pub line: Color,
    /// A quiet button.
    pub control: Color,
    /// The same under the pointer.
    pub over: Color,
    /// Something without a ground of its own, under the pointer.
    pub hover: Color,
    /// Pressed, or chosen among others.
    pub press: Color,
    /// Behind buttons that belong together.
    pub group: Color,
    /// Controls that float over the picture.
    pub glass: Color,
    /// The main action, with white text.
    pub accent: Color,
    pub accent_hover: Color,
    /// The accent as a line, an icon or text.
    pub glow: Color,
    /// Behind something selected.
    pub tint: Color,
    pub red: Color,
    pub red_hover: Color,
    /// Red as text.
    pub alarm: Color,
    pub alarm_tint: Color,
    pub shadow: Color,
}

impl Theme {
    pub const LIGHT: Self = Self {
        dark: false,
        bar: 0xffffffff,
        canvas: 0xf6f6f6ff,
        raised: 0xffffffff,
        ink: 0x000000d9,
        sub: 0x000000a3,
        faint: 0x00000059,
        line: 0x00000029,
        control: 0x00000013,
        hover: 0x0000000d,
        press: 0x00000021,
        over: 0x0000001f,
        group: 0x00000009,
        glass: 0xfafafaff,
        accent: 0x0a7d74ff,
        accent_hover: 0x096e66ff,
        glow: 0x076a62ff,
        tint: 0x0a7d741f,
        red: 0xdf2229ff,
        red_hover: 0xc91c23ff,
        alarm: 0xc41d24ff,
        alarm_tint: 0xff383c1f,
        shadow: 0x00000033,
    };
    pub const DARK: Self = Self {
        dark: true,
        bar: 0x282827ff,
        canvas: 0x1e1e1eff,
        raised: 0x3a3a39ff,
        ink: 0xffffffde,
        sub: 0xffffffad,
        faint: 0xffffff5c,
        line: 0xffffff30,
        control: 0xffffff17,
        hover: 0xffffff0f,
        press: 0xffffff29,
        over: 0xffffff26,
        group: 0xffffff0d,
        glass: 0x2c2c2bff,
        accent: 0x0c8177ff,
        accent_hover: 0x0d867cff,
        glow: 0x4fcabdff,
        tint: 0x3fc8ba2b,
        red: 0xdf2229ff,
        red_hover: 0xe9333aff,
        alarm: 0xff8488ff,
        alarm_tint: 0xff42452b,
        shadow: 0x00000073,
    };

    pub const fn new(dark: bool, contrast: bool) -> Self {
        let mut theme = if dark { Self::DARK } else { Self::LIGHT };
        if contrast {
            let strong = if dark { 0xffffff00 } else { 0 };
            theme.line = strong | 0x80;
            theme.control = strong | 0x26;
            theme.hover = strong | 0x26;
            theme.over = strong | 0x3c;
            theme.press = strong | 0x48;
            theme.sub = if dark { 0xffffffcc } else { 0x000000bf };
            theme.faint = if dark { 0xffffff8c } else { 0x0000008c };
        }
        theme
    }
}
