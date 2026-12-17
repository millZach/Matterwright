use crate::{Panel, Pass, Rgb, Role, Swatch, camera::Frame, surface::INK};
use png::{ColorType, Compression, Encoder, EncodingError};

pub const PAPER: Rgb = [245, 248, 250];
const RULE: Rgb = [202, 213, 222];
const ACCENT: Rgb = [36, 102, 125];
pub const ADDED: Rgb = [0, 146, 131];
pub const REMOVED: Rgb = [202, 66, 75];
pub const CHANGED: Rgb = [218, 140, 14];

pub fn color(index: usize) -> Rgb {
    const PALETTE: [Rgb; 10] = [
        [68, 103, 151],
        [224, 139, 64],
        [36, 155, 144],
        [177, 77, 108],
        [139, 121, 179],
        [130, 159, 71],
        [204, 98, 69],
        [76, 154, 201],
        [163, 125, 90],
        [91, 97, 118],
    ];
    if let Some(&color) = PALETTE.get(index) {
        return color;
    }
    // A permutation of a 32^3 RGB lattice, disjoint from the hand-picked
    // colors above. More entries than can fit on even the largest sheet.
    let code = index.wrapping_mul(0x4e6d);
    [0, 5, 10].map(|shift| 32 + 6 * ((code >> shift) & 31usize) as u8)
}

pub struct Layout {
    size: [usize; 2],
    columns: usize,
    cell: [usize; 2],
    pub viewport: [usize; 2],
    legend_cols: usize,
    legend_y: usize,
}

impl Layout {
    pub fn new(
        size: [usize; 2],
        views: usize,
        compare: bool,
        legend: &[Swatch],
    ) -> Result<Self, String> {
        let [w, h] = size;
        if w.saturating_mul(h) > 16_777_216 || w < 192 || h < 152 {
            return Err("expected at least 192 by 152 pixels and at most 16 megapixels".into());
        }
        let columns = if compare {
            3
        } else {
            (views as f64).sqrt().ceil() as usize
        };
        let rows = if compare {
            views
        } else {
            views.div_ceil(columns)
        };
        let longest = legend
            .iter()
            .map(|s| s.name.chars().count())
            .max()
            .unwrap_or(0);
        let swatch_width = (40 + 12 * longest).clamp(96, 180);
        let legend_cols = (w / swatch_width).min(legend.len()).max(1);
        let legend_height = if legend.is_empty() {
            0
        } else {
            16 + 26 * legend.len().div_ceil(legend_cols)
        };
        let legend_y = h.saturating_sub(legend_height);
        let cell = [w / columns, legend_y / rows];
        if cell[0] < 192 || cell[1] < 152 {
            return Err(
                "sheet too small for panels and legend, increase size or use fewer cameras".into(),
            );
        }
        Ok(Self {
            size,
            columns,
            cell,
            viewport: [cell[0] - 16, cell[1] - 88],
            legend_cols,
            legend_y,
        })
    }

    pub fn origin(&self, index: usize) -> [usize; 2] {
        [
            index % self.columns * self.cell[0] + 8,
            index / self.columns * self.cell[1] + 32,
        ]
    }
}

pub struct Page {
    pub layout: Layout,
    rgb: Vec<Rgb>,
}

impl Page {
    pub fn new(layout: Layout, legend: &[Swatch]) -> Self {
        let [width, height] = layout.size;
        let columns = layout.legend_cols;
        let dy = layout.legend_y;
        let mut page = Self {
            layout,
            rgb: vec![PAPER; width * height],
        };
        if !legend.is_empty() {
            page.rect(0, dy, width, 1, RULE);
            let cell = width / columns;
            for (i, swatch) in legend.iter().enumerate() {
                let (x, y) = (cell * (i % columns) + 14, dy + 14 + (i / columns) * 26);
                page.rect(x, y, 14, 14, swatch.color);
                let scale = if swatch.name.chars().count() * 12 + 40 <= cell {
                    2
                } else {
                    1
                };
                page.text(
                    x + 22,
                    y + if scale == 1 { 4 } else { 0 },
                    &swatch.name,
                    scale,
                    INK,
                    cell - 40,
                );
            }
        }
        page
    }

    pub fn draw(&mut self, panel: &Panel, name: &str, frame: &Frame, pass: &Pass, colors: &[Rgb]) {
        let [x, y] = panel.origin;
        let [w, h] = self.layout.viewport;
        let width = self.layout.size[0];
        let (left, top) = (x - 8, y - 32);
        if left > 0 {
            self.rect(left, top, 1, h + 88, RULE);
        }
        if top > 0 {
            self.rect(left, top, w + 16, 1, RULE);
        }
        let pass = match pass {
            Pass::Shaded => "Shaded",
            Pass::Lines => "Lines",
            Pass::Parts => "Parts",
            Pass::Groups { .. } => "Groups",
            Pass::Depth => "Depth",
            Pass::Normal => "Normal",
        };
        let label = match panel.role {
            Role::View => pass.to_owned(),
            Role::Before => format!("Before / {pass}"),
            Role::After => format!("After / {pass}"),
            Role::Change => format!("Change {:.2}%", panel.changed_fraction.unwrap() * 100.),
        };
        let name = if name == "Three-quarter" && w < 360 {
            "3/4"
        } else {
            name
        };
        let scale = if (name.chars().count() + label.len()) * 12 + 32 <= w {
            2
        } else {
            1
        };
        let right = label.len() * 6 * scale;
        let ty = top + if scale == 2 { 13 } else { 16 };
        self.text(x + 8, ty, name, scale, INK, w - right - 24);
        self.text(x + w - right - 6, ty, &label, scale, ACCENT, right);
        for (row, data) in colors.chunks(w).enumerate() {
            let start = (y + row) * width + x;
            self.rgb[start..start + w].copy_from_slice(data);
        }
        self.axes(x + w - 28, y + h + 27, frame);
        if !frame.perspective {
            self.scale(x + 8, y + h + 27, w, frame.pitch);
        }
        if matches!(panel.role, Role::Change) && w >= 325 {
            let start = x + w - 151;
            for (dx, dy, color, label) in [
                (0, 17, ADDED, "New"),
                (44, 17, REMOVED, "Gone"),
                (0, 31, CHANGED, "Depth / part"),
            ] {
                self.rect(start + dx, y + h + dy, 8, 8, color);
                self.text(start + dx + 12, y + h + dy, label, 1, INK, 75);
            }
        }
    }

    fn scale(&mut self, x: usize, y: usize, w: usize, pitch: f64) {
        let max_pixels = (w / 4).min(110);
        let target = max_pixels as f64 * pitch;
        let base = 10_f64.powf(target.log10().floor());
        let length = if target >= 5. * base {
            5. * base
        } else if target >= 2. * base {
            2. * base
        } else {
            base
        };
        let pixels = (length / pitch).round() as usize;
        let label = if (0.001..10000.).contains(&length) {
            format!("{length:.3}")
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_owned()
        } else {
            format!("{length:.0e}")
        };
        self.rect(x, y, pixels, 2, INK);
        for k in [0, pixels] {
            self.rect(x + k, y - 4, 2, 10, INK);
        }
        let scale = if w > 300 { 2 } else { 1 };
        self.text(
            x + pixels + 9,
            y - 3 * scale,
            &label,
            scale,
            INK,
            w - pixels - 78,
        );
    }

    fn axes(&mut self, x: usize, y: usize, frame: &Frame) {
        for (i, (letter, color)) in [
            ("X", [194, 64, 58]),
            ("Y", [21, 137, 92]),
            ("Z", [43, 109, 194]),
        ]
        .into_iter()
        .enumerate()
        {
            let (dx, dy) = (frame.right[i], -frame.up[i]);
            if dx * dx + dy * dy < 0.04 {
                continue;
            }
            let offset = |n: f64| {
                (
                    (x as f64 + dx * n).round() as usize,
                    (y as f64 + dy * n).round() as usize,
                )
            };
            for n in 0..=15 {
                let (px, py) = offset(n as f64);
                self.rect(px, py, 2, 2, color);
            }
            let (tx, ty) = offset(21.);
            self.text(tx - 2, ty - 3, letter, 1, color, 6);
        }
        self.rect(x - 1, y - 1, 4, 4, INK);
    }

    fn rect(&mut self, x: usize, y: usize, w: usize, h: usize, color: Rgb) {
        for row in y..y + h {
            let offset = self.layout.size[0] * row + x;
            self.rgb[offset..offset + w].fill(color);
        }
    }

    fn text(&mut self, x: usize, y: usize, text: &str, scale: usize, color: Rgb, width: usize) {
        let limit = width / (6 * scale);
        let clipped = text.chars().count() > limit;
        for (i, c) in text.chars().take(limit).enumerate() {
            let c = if clipped && i + 1 == limit {
                '~'
            } else {
                c.to_ascii_uppercase()
            };
            for (row, bits) in glyph(c).into_iter().enumerate() {
                for col in 0..5 {
                    if bits & (16 >> col) != 0 {
                        self.rect(
                            x + (6 * i + col) * scale,
                            y + row * scale,
                            scale,
                            scale,
                            color,
                        );
                    }
                }
            }
        }
    }

    pub fn encode(self) -> Result<Vec<u8>, EncodingError> {
        let [w, h] = self.layout.size;
        let mut bytes = Vec::new();
        let mut encoder = Encoder::new(&mut bytes, w as u32, h as u32);
        encoder.set_color(ColorType::Rgb);
        encoder.set_compression(Compression::Fast);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(self.rgb.as_flattened())?;
        writer.finish()?;
        Ok(bytes)
    }
}

// Five columns, seven rows, high bit on the left.
#[rustfmt::skip]
fn glyph(c:char)->[u8;7]{
    match c {
        'A'=>[14,17,17,31,17,17,17], 'B'=>[30,17,17,30,17,17,30],
        'C'=>[15,16,16,16,16,16,15], 'D'=>[30,17,17,17,17,17,30],
        'E'=>[31,16,16,30,16,16,31], 'F'=>[31,16,16,30,16,16,16],
        'G'=>[15,16,16,23,17,17,15], 'H'=>[17,17,17,31,17,17,17],
        'I'=>[14,4,4,4,4,4,14],     'J'=>[7,2,2,2,2,18,12],
        'K'=>[17,18,20,24,20,18,17], 'L'=>[16,16,16,16,16,16,31],
        'M'=>[17,27,21,21,17,17,17], 'N'=>[17,25,25,21,19,19,17],
        'O'=>[14,17,17,17,17,17,14], 'P'=>[30,17,17,30,16,16,16],
        'Q'=>[14,17,17,17,21,18,13], 'R'=>[30,17,17,30,20,18,17],
        'S'=>[15,16,16,14,1,1,30],   'T'=>[31,4,4,4,4,4,4],
        'U'=>[17,17,17,17,17,17,14], 'V'=>[17,17,17,17,17,10,4],
        'W'=>[17,17,17,21,21,21,10], 'X'=>[17,17,10,4,10,17,17],
        'Y'=>[17,17,10,4,4,4,4],     'Z'=>[31,1,2,4,8,16,31],
        '0'=>[14,17,19,21,25,17,14], '1'=>[4,12,4,4,4,4,14],
        '2'=>[14,17,1,2,4,8,31],     '3'=>[30,1,1,14,1,1,30],
        '4'=>[2,6,10,18,31,2,2],     '5'=>[31,16,16,30,1,1,30],
        '6'=>[14,16,16,30,17,17,14], '7'=>[31,1,2,4,8,8,8],
        '8'=>[14,17,17,14,17,17,14], '9'=>[14,17,17,15,1,1,14],
        '%'=>[25,25,2,4,8,19,19],   '/'=>[1,1,2,4,8,16,16],
        '-'=>[0,0,0,31,0,0,0],       '_'=>[0,0,0,0,0,0,31],
        '.'=>[0,0,0,0,0,12,12],      '+'=>[0,4,4,31,4,4,0],
        '~'=>[0,0,0,0,0,0,21],       ' '=>[0;7],
        _=>[14,17,1,2,4,0,4],
    }
}
