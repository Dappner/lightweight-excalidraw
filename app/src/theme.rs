use eframe::egui::Color32;

/// Colours for the app's own surfaces (start screen, palette, notices). The drawing itself uses
/// the file's background, through Excalidraw's dark theme filter when `dark`.
pub struct Palette {
    /// The dark appearance (the canvas is in Excalidraw's dark theme too).
    pub dark: bool,
    /// The tab strip behind the tabs.
    pub chrome: Color32,
    pub content: Color32,
    /// Gallery cards on the start screen.
    pub card: Color32,
    pub hover: Color32,
    pub separator: Color32,
    pub text: Color32,
    pub text_weak: Color32,
    pub accent: Color32,
    pub error: Color32,
}

pub fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            dark,
            chrome: Color32::from_gray(22),
            content: Color32::from_gray(30),
            card: Color32::from_gray(38),
            hover: Color32::from_gray(40),
            separator: Color32::from_gray(58),
            text: Color32::from_gray(225),
            text_weak: Color32::from_gray(140),
            accent: Color32::from_rgb(10, 132, 255),
            error: Color32::from_rgb(255, 105, 97),
        }
    } else {
        Palette {
            dark,
            chrome: Color32::from_gray(218),
            content: Color32::from_gray(246),
            card: Color32::WHITE,
            hover: Color32::from_gray(232),
            separator: Color32::from_gray(210),
            text: Color32::from_gray(30),
            text_weak: Color32::from_gray(110),
            accent: Color32::from_rgb(0, 122, 255),
            error: Color32::from_rgb(200, 40, 30),
        }
    }
}
