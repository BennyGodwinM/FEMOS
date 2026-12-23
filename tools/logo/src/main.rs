//! Renders every Stressfield PNG and the Windows .ico from the SVG sources in `assets\`.
//!
//! `cargo run --release --manifest-path tools\logo\Cargo.toml [-- --preview <dir>]`
//! `--preview` also writes nearest-neighbour enlargements of the icons for pixel checking.

use resvg::tiny_skia::{Color, FilterQuality, Paint, Pixmap, PixmapPaint, Rect, Transform};
use resvg::usvg;
use std::{error::Error, fs, path::Path, path::PathBuf};

type Res<T> = Result<T, Box<dyn Error>>;

const PNG_SIZES: [u32; 8] = [16, 24, 32, 48, 64, 128, 256, 512];
const ICO_SIZES: [u32; 6] = [16, 24, 32, 48, 64, 256];

/// Renders an SVG file at the given pixel height, keeping its aspect ratio.
fn render(path: &Path, height: u32) -> Res<Pixmap> {
    let data = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let tree = usvg::Tree::from_data(&data, &usvg::Options::default())
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let scale = height as f32 / tree.size().height();
    let width = (tree.size().width() * scale).round() as u32;
    let mut pm = Pixmap::new(width, height).ok_or("empty image")?;
    resvg::render(&tree, Transform::from_scale(scale, scale), &mut pm.as_mut());
    Ok(pm)
}

/// Sizes up to 32 px have their own pixel-grid drawing.
fn icon(assets: &Path, size: u32) -> Res<Pixmap> {
    let source = match size {
        16 | 24 | 32 => assets.join(format!("src/logo-{size}.svg")),
        _ => assets.join("logo.svg"),
    };
    render(&source, size)
}

fn straight_rgba(pm: &Pixmap) -> Vec<u8> {
    pm.pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect()
}

fn write_ico(assets: &Path, path: &Path) -> Res<()> {
    let mut dir = ico::IconDir::new(ico::ResourceType::Icon);
    for size in ICO_SIZES {
        let pm = icon(assets, size)?;
        let image = ico::IconImage::from_rgba_data(size, size, straight_rgba(&pm));
        // Classic BMP entries below 256 px (every loader reads them), PNG for 256.
        dir.add_entry(if size < 256 {
            ico::IconDirEntry::encode_as_bmp(&image)?
        } else {
            ico::IconDirEntry::encode_as_png(&image)?
        });
    }
    dir.write(fs::File::create(path)?)?;

    // Read the directory back and check that every size is really there.
    let back = ico::IconDir::read(fs::File::open(path)?)?;
    let found: Vec<u32> = back.entries().iter().map(|e| e.width()).collect();
    for e in back.entries() {
        e.decode()?;
        println!(
            "ico entry {}x{} {}",
            e.width(),
            e.height(),
            if e.is_png() { "png" } else { "bmp" }
        );
    }
    if found != ICO_SIZES {
        return Err(format!("ico holds {found:?}, expected {ICO_SIZES:?}").into());
    }
    Ok(())
}

/// 5x7 bitmap letters for the contact sheet labels only.
fn glyph(c: char) -> [u8; 7] {
    match c {
        'A' => [14, 17, 17, 31, 17, 17, 17],
        'B' => [30, 17, 17, 30, 17, 17, 30],
        'C' => [14, 17, 16, 16, 16, 17, 14],
        'D' => [30, 17, 17, 17, 17, 17, 30],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'H' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [14, 4, 4, 4, 4, 4, 14],
        'J' => [7, 2, 2, 2, 2, 18, 12],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 25, 21, 19, 17, 17, 17],
        'O' => [14, 17, 17, 17, 17, 17, 14],
        'P' => [30, 17, 17, 30, 16, 16, 16],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'Y' => [17, 17, 10, 4, 4, 4, 4],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 2, 4, 8, 31],
        '3' => [30, 1, 1, 14, 1, 1, 30],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 30, 1, 1, 17, 14],
        '6' => [6, 8, 16, 30, 17, 17, 14],
        _ => [0; 7],
    }
}

fn fill(pm: &mut Pixmap, x: i32, y: i32, w: u32, h: u32, color: Color) {
    let mut paint = Paint::default();
    paint.set_color(color);
    if let Some(r) = Rect::from_xywh(x as f32, y as f32, w as f32, h as f32) {
        pm.fill_rect(r, &paint, Transform::identity(), None);
    }
}

fn label(pm: &mut Pixmap, x: i32, y: i32, text: &str, color: Color) {
    const PX: i32 = 2;
    for (i, c) in text.chars().enumerate() {
        for (row, bits) in glyph(c).iter().enumerate() {
            for col in 0..5 {
                if bits & (16 >> col) != 0 {
                    let gx = x + (i as i32 * 6 + col) * PX;
                    fill(pm, gx, y + row as i32 * PX, PX as u32, PX as u32, color);
                }
            }
        }
    }
}

fn blit(dst: &mut Pixmap, src: &Pixmap, x: i32, y: i32, zoom: f32) {
    let paint = PixmapPaint {
        quality: FilterQuality::Nearest,
        ..PixmapPaint::default()
    };
    let t = Transform::from_row(zoom, 0.0, 0.0, zoom, x as f32, y as f32);
    dst.draw_pixmap(0, 0, src.as_ref(), &paint, t, None);
}

fn contact_sheet(concepts: &Path) -> Res<()> {
    const SIZES: [u32; 4] = [256, 64, 32, 16];
    const ROWS: [(&str, &str); 3] = [
        ("a", "A   HOLE IN A LOADED PLATE"),
        ("b", "B   DEFORMED MESH"),
        ("c", "C   S TRAJECTORIES"),
    ];
    const PANEL: i32 = 256 + 64 + 32 + 16 + 5 * 24;
    const ROW_H: i32 = 340;
    let mut sheet = Pixmap::new(2 * PANEL as u32, 3 * ROW_H as u32).ok_or("sheet")?;
    let black = Color::BLACK;
    let white = Color::WHITE;
    for (r, (id, name)) in ROWS.iter().enumerate() {
        let top = r as i32 * ROW_H;
        for (panel, (bg, ink)) in [(black, white), (white, black)].into_iter().enumerate() {
            let left = panel as i32 * PANEL;
            fill(&mut sheet, left, top, PANEL as u32, ROW_H as u32, bg);
            label(&mut sheet, left + 24, top + 16, name, ink);
            let mut x = left + 24;
            for size in SIZES {
                let pm = render(&concepts.join(format!("concept-{id}.svg")), size)?;
                blit(&mut sheet, &pm, x, top + 44, 1.0);
                label(&mut sheet, x, top + 312, &size.to_string(), ink);
                x += size as i32 + 24;
            }
        }
    }
    sheet.save_png(concepts.join("sheet.png"))?;
    Ok(())
}

/// Each small icon enlarged with hard pixels, on black and on white.
fn previews(assets: &Path, out: &Path) -> Res<()> {
    fs::create_dir_all(out)?;
    let shown = [(16u32, 16u32), (24, 11), (32, 8), (48, 6), (64, 4)];
    let width: u32 = shown.iter().map(|(s, z)| s * z + 24).sum::<u32>() + 24;
    let mut pm = Pixmap::new(width, 600).ok_or("preview")?;
    fill(&mut pm, 0, 0, width, 300, Color::BLACK);
    fill(&mut pm, 0, 300, width, 300, Color::WHITE);
    let mut x = 24;
    for (size, zoom) in shown {
        let img = icon(assets, size)?;
        for y in [20, 320] {
            blit(&mut pm, &img, x, y, zoom as f32);
        }
        x += (size * zoom) as i32 + 24;
    }
    pm.save_png(out.join("zoom.png"))?;

    // The transparent files composited on the backgrounds they are meant for.
    let mut bg = Pixmap::new(1100, 560).ok_or("preview")?;
    fill(&mut bg, 0, 0, 1100, 140, Color::BLACK);
    fill(&mut bg, 0, 140, 1100, 140, Color::WHITE);
    fill(&mut bg, 0, 280, 550, 280, Color::BLACK);
    fill(&mut bg, 550, 280, 550, 280, Color::WHITE);
    blit(&mut bg, &render(&assets.join("wordmark-dark.svg"), 128)?, 8, 6, 1.0);
    blit(&mut bg, &render(&assets.join("wordmark-light.svg"), 128)?, 8, 146, 1.0);
    for x in [20, 570] {
        blit(&mut bg, &render(&assets.join("logo-mark.svg"), 256)?, x, 292, 1.0);
        blit(&mut bg, &render(&assets.join("logo.svg"), 256)?, x + 270, 292, 1.0);
    }
    bg.save_png(out.join("backgrounds.png"))?;
    Ok(())
}

fn main() -> Res<()> {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let concepts = assets.join("concepts");

    for id in ["a", "b", "c"] {
        render(&concepts.join(format!("concept-{id}.svg")), 256)?
            .save_png(concepts.join(format!("concept-{id}.png")))?;
    }
    contact_sheet(&concepts)?;

    for size in PNG_SIZES {
        icon(&assets, size)?.save_png(assets.join(format!("icon-{size}.png")))?;
    }
    for name in ["wordmark-dark", "wordmark-light"] {
        render(&assets.join(format!("{name}.svg")), 128)?
            .save_png(assets.join(format!("{name}.png")))?;
    }
    write_ico(&assets, &assets.join("stressfield.ico"))?;

    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some("--preview") {
        let dir = PathBuf::from(args.next().ok_or("--preview needs a directory")?);
        previews(&assets, &dir)?;
    }
    println!("assets written");
    Ok(())
}
