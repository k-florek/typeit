//! Printing: PDF, PNG and the desktop's own print dialog.
use crate::doc::{Document, TWIPS_PER_POINT};
use crate::render::{DPI, Sheet, palette};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Writes a file so that a failure part-way never damages an existing one.
pub fn write_file(path: &Path, data: &[u8]) -> io::Result<()> {
    // Follow links, so that saving through one updates the file it names.
    let path = &std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{}.part", std::process::id()));
    let part = path.with_file_name(name);
    let result = (|| {
        let mut file = std::fs::File::create(&part)?;
        if let Ok(existing) = std::fs::metadata(path) {
            file.set_permissions(existing.permissions())?;
        }
        file.write_all(data)?;
        file.sync_all()?;
        std::fs::rename(&part, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

/// Every sheet as a full-page 300 dpi image, so the PDF is what was on screen.
pub fn pdf(doc: &Document, paper: [u8; 3]) -> Vec<u8> {
    let colours: Vec<u8> = palette(paper).concat();
    let mut pdf = Pdf::new();
    let (catalog, tree) = (Ref::new(1), Ref::new(2));
    let ids = |page: usize| {
        let base = 3 + page as i32 * 3;
        (Ref::new(base), Ref::new(base + 1), Ref::new(base + 2))
    };
    let count = doc.pages().len();
    let width = doc.setup.width as f32 / TWIPS_PER_POINT as f32;
    let height = doc.setup.height as f32 / TWIPS_PER_POINT as f32;

    pdf.catalog(catalog).pages(tree);
    pdf.pages(tree).kids((0..count).map(|p| ids(p).0)).count(count as i32);
    for index in 0..count {
        let (page_id, image_id, content_id) = ids(index);
        let sheet = Sheet::render(doc, index);

        let mut page = pdf.page(page_id);
        page.media_box(Rect::new(0.0, 0.0, width, height)).parent(tree).contents(content_id);
        page.resources().x_objects().pair(Name(b"Sheet"), image_id);
        page.finish();

        let mut encoder =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(&sheet.paper).expect("writing to memory");
        let data = encoder.finish().expect("writing to memory");
        let mut image = pdf.image_xobject(image_id, &data);
        image.filter(Filter::FlateDecode);
        image.width(sheet.width).height(sheet.height);
        image.color_space().indexed(Name(b"DeviceRGB"), 255, &colours);
        image.bits_per_component(8);
        image.finish();

        let mut content = Content::new();
        content.transform([width, 0.0, 0.0, height, 0.0, 0.0]).x_object(Name(b"Sheet"));
        pdf.stream(content_id, &content.finish());
    }
    pdf.finish()
}

pub fn png(doc: &Document, page: usize) -> Vec<u8> {
    let sheet = Sheet::render(doc, page);
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, sheet.width as u32, sheet.height as u32);
    encoder.set_color(png::ColorType::Indexed);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_palette(palette(doc.setup.paper.rgb()).concat());
    let per_metre = (DPI as f32 / 0.0254).round() as u32;
    encoder.set_pixel_dims(Some(png::PixelDimensions {
        xppu: per_metre,
        yppu: per_metre,
        unit: png::Unit::Meter,
    }));
    let mut writer = encoder.write_header().expect("writing to memory");
    writer.write_image_data(&sheet.paper).expect("writing to memory");
    writer.finish().expect("writing to memory");
    out
}

/// Where each sheet goes: the chosen name for one, numbered names for several.
pub fn png_paths(path: &Path, pages: usize) -> Vec<PathBuf> {
    if pages == 1 {
        return vec![path.to_owned()];
    }
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    (1..=pages).map(|n| path.with_file_name(format!("{stem}-{n}.png"))).collect()
}

/// Shows the system print dialog and prints. Returns a message for the user.
/// Blocks until the dialog closes, so call it off the interface thread.
pub fn print(pdf: &[u8], title: &str, width_mm: f64, height_mm: f64) -> Result<String, String> {
    let path = temporary_pdf(pdf).map_err(|e| format!("Could not prepare the print job: {e}"))?;
    match system_dialog(&path, title, width_mm, height_mm) {
        Ok(message) => {
            let _ = std::fs::remove_file(&path);
            Ok(message)
        }
        // The viewer reads the file after we return, so it has to stay.
        Err(reason) => open_in_viewer(&path)
            .map(|()| format!("{reason} Opened the document in your PDF viewer to print from there."))
            .map_err(|e| format!("{reason} Opening a PDF viewer failed too: {e}")),
    }
}

fn temporary_pdf(pdf: &[u8]) -> io::Result<PathBuf> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let path = std::env::temp_dir().join(format!("typeit-{}-{nanos}.pdf", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&path)?.write_all(pdf)?;
    Ok(path)
}

#[cfg(target_os = "linux")]
fn system_dialog(path: &Path, title: &str, width: f64, height: f64) -> Result<String, String> {
    use ashpd::desktop::ResponseError;
    use ashpd::desktop::print::{
        Orientation, PageSetup, PreparePrintOptions, PrintOptions, PrintProxy, Settings,
    };
    use std::os::fd::AsFd;

    let job = async {
        let file = std::fs::File::open(path)?;
        let proxy = PrintProxy::new().await?;
        let orientation = if width > height { Orientation::Landscape } else { Orientation::Portrait };
        // Paper sizes are described upright; the orientation turns them.
        let page = PageSetup::default()
            .set_width(width.min(height))
            .set_height(width.max(height))
            .set_orientation(orientation)
            .set_margin_top(0.0)
            .set_margin_bottom(0.0)
            .set_margin_left(0.0)
            .set_margin_right(0.0);
        let options = PreparePrintOptions::default().set_modal(true);
        let settings = Settings::default().set_orientation(orientation);
        let ready =
            proxy.prepare_print(None, title, settings, page, options).await?.response()?;
        let options = PrintOptions::default().set_token(ready.token).set_modal(true);
        proxy.print(None, title, &file.as_fd(), options).await?.response()?;
        Ok::<(), ashpd::Error>(())
    };
    match pollster::block_on(job) {
        Ok(()) => Ok("Sent to the printer.".into()),
        Err(ashpd::Error::Response(ResponseError::Cancelled)) => Ok("Printing cancelled.".into()),
        Err(error) => Err(format!("The system print dialog is not available ({error}).")),
    }
}

#[cfg(not(target_os = "linux"))]
fn system_dialog(_: &Path, _: &str, _: f64, _: f64) -> Result<String, String> {
    Err(String::new())
}

fn open_in_viewer(path: &Path) -> io::Result<()> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program).arg(path).spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two_pages() -> Document {
        let mut doc = Document::with_seed(5);
        doc.type_text("One");
        doc.next_sheet();
        doc.type_text("Two");
        doc
    }

    #[test]
    fn png_pixels_are_the_rendered_sheet() {
        let doc = two_pages();
        let data = png(&doc, 1);
        let decoder = png::Decoder::new(io::Cursor::new(&data));
        let mut reader = decoder.read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut pixels).unwrap();
        assert!(pixels == Sheet::render(&doc, 1).paper);
    }

    #[test]
    fn several_sheets_get_numbered_images() {
        let path = Path::new("/a/letter.png");
        assert_eq!(png_paths(path, 1), [PathBuf::from("/a/letter.png")]);
        assert_eq!(png_paths(path, 2)[1], PathBuf::from("/a/letter-2.png"));
    }

    #[test]
    fn saving_replaces_a_file_whole() {
        let path = std::env::temp_dir().join(format!("typeit-test-{}", std::process::id()));
        write_file(&path, b"first").unwrap();
        write_file(&path, b"second").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        std::fs::remove_file(&path).unwrap();
    }
}
