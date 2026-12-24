// The Windowsill icons, drawn in code (at run time for the tray and the windows, at build time for the
// files in assets, where build.rs `include!`s this file). All share one shape: a window with one lit
// pane, on its sill. The colours go with those of Porchlight's icons.

/// One icon of the pack: colours as 0xRRGGBB.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IconStyle {
    /// Stored in the settings.
    pub id: &'static str,
    pub name: &'static str,
    /// Background gradient, start and end.
    pub bg1: u32,
    pub bg2: u32,
    pub frame: u32,
    pub pane: u32,
    pub lit: u32,
    /// The colour its colour scheme is built on.
    pub seed: u32,
}

const fn style(id: &'static str, name: &'static str, c: [u32; 5], seed: u32) -> IconStyle {
    IconStyle { id, name, bg1: c[0], bg2: c[1], frame: c[2], pane: c[3], lit: c[4], seed }
}

/// The pack, in its order; the first is the default.
pub const ICONS: [IconStyle; 15] = [
    style("windowsill", "Windowsill", [0x6fa6ff, 0x6fa6ff, 0x102c72, 0xcfe9ff, 0xffd76a], 0x6fa6ff),
    style("meadow", "Meadow", [0xc9ff91, 0x46dcaa, 0x074239, 0xe4ffe6, 0xffd24a], 0x46dcaa),
    style("lagoon", "Lagoon", [0x91fff0, 0x00b7d6, 0x063752, 0xd3fffb, 0xffd76a], 0x00b7d6),
    style("lilac", "Lilac", [0xe9d3ff, 0xa687ff, 0x3b176f, 0xf5e8ff, 0xffd76a], 0xa687ff),
    style("orchid", "Orchid", [0xffc0eb, 0xee68ad, 0x611452, 0xffe6f5, 0xffd76a], 0xee68ad),
    style("honey", "Honey", [0xfff398, 0xffab31, 0x442509, 0xfff6cf, 0xff7a2f], 0xffab31),
    style("peach", "Peach", [0xffdb9a, 0xff8066, 0x622337, 0xffeede, 0xffcf3f], 0xff8066),
    style("cherry", "Cherry", [0xff7368, 0xc81746, 0xfff8eb, 0x8f1236, 0xffd76a], 0xc81746),
    style("cobalt", "Cobalt", [0x439cff, 0x1634bd, 0xf6fbff, 0x12309e, 0xffd76a], 0x1634bd),
    style("evergreen", "Evergreen", [0x119780, 0x02443f, 0xdbffe8, 0x04564d, 0xffd76a], 0x119780),
    style("firefly", "Firefly", [0x253358, 0x060c1c, 0xffc455, 0x2a3a66, 0xfff3b0], 0xffc455),
    style("aurora", "Aurora", [0x163e49, 0x04141e, 0x58f9c4, 0x174b56, 0xffe895], 0x58f9c4),
    style("ice", "Ice", [0x203d69, 0x060e21, 0x68dfff, 0x234a7d, 0xf2fdff], 0x68dfff),
    style("neon", "Neon", [0x382159, 0x100b24, 0xe4b4ff, 0x452a6d, 0xff7ad9], 0xe4b4ff),
    style("eclipse", "Eclipse", [0x393b42, 0x090a0e, 0xf4f5fa, 0x3c3e47, 0xff3b5f], 0xd51f46),
];

/// The icon with this id, or the default one.
#[allow(dead_code)]
pub fn icon_style(id: &str) -> &'static IconStyle {
    ICONS.iter().find(|i| i.id == id).unwrap_or(&ICONS[0])
}

/// Sizes in the .ico files.
#[allow(dead_code)]
pub const ICO_SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

/// The icon as ARGB pixels (not premultiplied). `dot`: status dot colour as 0xRRGGBB, or None.
pub fn render_icon(style: &IconStyle, size: u32, dot: Option<u32>) -> Vec<u32> {
    let n = size as f32;
    let ss = 4; // supersampling per axis
    let mut out = vec![0u32; (size * size) as usize];
    for py in 0..size {
        for px in 0..size {
            let (mut r, mut g, mut b, mut a) = (0f32, 0f32, 0f32, 0f32);
            for sy in 0..ss {
                for sx in 0..ss {
                    let x = (px as f32 + (sx as f32 + 0.5) / ss as f32) / n;
                    let y = (py as f32 + (sy as f32 + 0.5) / ss as f32) / n;
                    let c = sample(style, x, y, dot);
                    let ca = ((c >> 24) & 0xff) as f32 / 255.0;
                    r += ((c >> 16) & 0xff) as f32 * ca;
                    g += ((c >> 8) & 0xff) as f32 * ca;
                    b += (c & 0xff) as f32 * ca;
                    a += ca;
                }
            }
            let k = (ss * ss) as f32;
            let alpha = a / k;
            let (r, g, b) = if a > 0.0 { (r / a, g / a, b / a) } else { (0.0, 0.0, 0.0) };
            out[(py * size + px) as usize] = ((alpha * 255.0).round() as u32) << 24 | (r as u32) << 16 | (g as u32) << 8 | b as u32;
        }
    }
    out
}

fn in_round_rect(x: f32, y: f32, x0: f32, y0: f32, x1: f32, y1: f32, rad: f32) -> bool {
    if x < x0 || x > x1 || y < y0 || y > y1 {
        return false;
    }
    let cx = x.clamp(x0 + rad, x1 - rad);
    let cy = y.clamp(y0 + rad, y1 - rad);
    (x - cx).powi(2) + (y - cy).powi(2) <= rad * rad
}

fn in_circle(x: f32, y: f32, cx: f32, cy: f32, r: f32) -> bool {
    (x - cx).powi(2) + (y - cy).powi(2) <= r * r
}

/// The shapes on a 34 x 34 grid, topmost first: left, top, right, bottom, corner radius.
type Shape = (f32, f32, f32, f32, f32);
const PANES: [Shape; 4] = [(10.0, 7.5, 16.2, 13.7, 0.0), (17.8, 7.5, 24.0, 13.7, 0.0), (10.0, 15.3, 16.2, 21.5, 0.0), (17.8, 15.3, 24.0, 21.5, 0.0)];
const LIT: usize = 1;
const FRAME: Shape = (8.0, 5.5, 26.0, 23.5, 2.0);
const SILL: Shape = (5.0, 25.0, 29.0, 28.5, 1.5);
const BACK: Shape = (0.0, 0.0, 34.0, 34.0, 8.0);

/// The colour at (x, y), both 0..1.
fn sample(i: &IconStyle, x: f32, y: f32, dot: Option<u32>) -> u32 {
    // status dot, bottom right, with a dark ring
    if let Some(d) = dot {
        if in_circle(x, y, 0.78, 0.78, 0.17) {
            return 0xff000000 | d;
        }
        if in_circle(x, y, 0.78, 0.78, 0.23) {
            return 0xff0e1116;
        }
    }
    let inside = |s: &Shape| in_round_rect(x * 34.0, y * 34.0, s.0, s.1, s.2, s.3, s.4);
    let color = if let Some(n) = PANES.iter().position(inside) {
        if n == LIT {
            i.lit
        } else {
            i.pane
        }
    } else if inside(&FRAME) || inside(&SILL) {
        i.frame
    } else if inside(&BACK) {
        // linear gradient from (0, 0) to (.35, 1)
        let t = ((x * 0.35 + y) / (0.35 * 0.35 + 1.0)).clamp(0.0, 1.0);
        let mix = |s: u32| {
            let (a, b) = (((i.bg1 >> s) & 0xff) as f32, ((i.bg2 >> s) & 0xff) as f32);
            ((a + (b - a) * t).round() as u32) << s
        };
        mix(16) | mix(8) | mix(0)
    } else {
        return 0;
    };
    0xff000000 | color
}

/// The icon as an SVG file.
#[allow(dead_code)]
pub fn svg_file(i: &IconStyle) -> String {
    let shape = |s: &Shape, fill: &str| format!("  <rect x=\"{}\" y=\"{}\" width=\"{:.1}\" height=\"{:.1}\" rx=\"{}\" fill=\"{fill}\"/>\n", s.0, s.1, s.2 - s.0, s.3 - s.1, s.4);
    let rect = |s: &Shape, c: u32| shape(s, &format!("#{c:06x}"));
    let back = format!("  <defs><linearGradient id=\"g\" x1=\"0\" y1=\"0\" x2=\".35\" y2=\"1\"><stop offset=\"0\" stop-color=\"#{:06x}\"/><stop offset=\"1\" stop-color=\"#{:06x}\"/></linearGradient></defs>\n{}", i.bg1, i.bg2, shape(&BACK, "url(#g)"));
    let panes: String = PANES.iter().enumerate().map(|(n, s)| rect(s, if n == LIT { i.lit } else { i.pane })).collect();
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1024\" height=\"1024\" viewBox=\"0 0 34 34\">\n  <title>{}</title>\n{}{}{}{panes}</svg>\n",
        i.name,
        back,
        rect(&FRAME, i.frame),
        rect(&SILL, i.frame)
    )
}

/// Builds a .ico file: 32-bit BMP entries, and for 256 px the given PNG.
#[allow(dead_code)]
pub fn ico_file(style: &IconStyle, sizes: &[u32], png256: &[u8]) -> Vec<u8> {
    let mut dir = Vec::new();
    let mut data = Vec::new();
    let header_len = 6 + 16 * sizes.len();
    dir.extend_from_slice(&[0, 0, 1, 0]);
    dir.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    for &s in sizes {
        if s == 256 {
            let offset = header_len + data.len();
            dir.extend_from_slice(&[0, 0, 0, 0, 1, 0, 32, 0]);
            dir.extend_from_slice(&(png256.len() as u32).to_le_bytes());
            dir.extend_from_slice(&(offset as u32).to_le_bytes());
            data.extend_from_slice(png256);
            continue;
        }
        let px = render_icon(style, s, None);
        let mut bmp = Vec::new();
        // BITMAPINFOHEADER, height doubled (XOR + AND masks)
        bmp.extend_from_slice(&40u32.to_le_bytes());
        bmp.extend_from_slice(&(s as i32).to_le_bytes());
        bmp.extend_from_slice(&((s * 2) as i32).to_le_bytes());
        bmp.extend_from_slice(&1u16.to_le_bytes());
        bmp.extend_from_slice(&32u16.to_le_bytes());
        bmp.extend_from_slice(&[0u8; 24]);
        for row in (0..s).rev() {
            for col in 0..s {
                bmp.extend_from_slice(&px[(row * s + col) as usize].to_le_bytes());
            }
        }
        let mask_row = s.div_ceil(32) * 4;
        bmp.extend(std::iter::repeat(0u8).take((mask_row * s) as usize));
        let offset = header_len + data.len();
        dir.push(s as u8);
        dir.push(s as u8);
        dir.extend_from_slice(&[0, 0, 1, 0, 32, 0]);
        dir.extend_from_slice(&(bmp.len() as u32).to_le_bytes());
        dir.extend_from_slice(&(offset as u32).to_le_bytes());
        data.extend(bmp);
    }
    dir.extend(data);
    dir
}
