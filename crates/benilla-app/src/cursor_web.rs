//! The page's cursors. winit builds a custom image cursor on the page in four asynchronous steps
//! the first time it is shown (an `ImageBitmap`, a canvas, a PNG blob, an image decode), each
//! waiting for a free moment between frames, so the first hover over a mob or a corpse would show
//! the old cursor for several frames. Here each cursor is a PNG blob URL the page decoded ahead,
//! cropped at the window's edge ([`crate::cursor_edge`]) and written to the canvas in the same frame.

use std::cell::RefCell;
use std::collections::HashMap;

use bevy::prelude::*;
use bevy::window::{CursorIcon, CursorOptions, CustomCursor, CustomCursorUrl};
use wasm_bindgen::JsCast;

use crate::cursor_edge::edge_crop;

/// The most cropped cursors kept; past it the cache is dropped and rebuilt as the pointer
/// moves, as a crop costs one 32×32 PNG.
const CROPPED_MAX: usize = 512;

thread_local! {
    /// Each cursor image's URL and decoded image, kept so the page keeps the pixels.
    static DECODED: RefCell<HashMap<AssetId<Image>, (String, web_sys::HtmlImageElement)>> =
        RefCell::new(HashMap::new());
    /// Image, crop width and height → its cropped URL and decoded image.
    static CROPPED: RefCell<HashMap<(AssetId<Image>, u32, u32), (String, web_sys::HtmlImageElement)>> =
        RefCell::new(HashMap::new());
}

/// `w`×`h` RGBA8 pixels as a PNG blob URL and its image, its decode started; `None` if any
/// step fails.
fn png_url(rgba: &[u8], w: u32, h: u32) -> Option<(String, web_sys::HtmlImageElement)> {
    use ::image::ImageEncoder;
    let mut png = Vec::new();
    ::image::codecs::png::PngEncoder::new(&mut png)
        .write_image(rgba, w, h, ::image::ExtendedColorType::Rgba8)
        .ok()?;
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(png.as_slice()));
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type("image/png");
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &opts).ok()?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).ok()?;
    let img = web_sys::HtmlImageElement::new().ok()?;
    img.set_src(&url);
    let _ = img.decode();
    Some((url, img))
}

/// `image` (RGBA8, `id`) as a PNG blob URL, its decode started, built once; `None` if any step
/// fails.
fn decoded_url(id: AssetId<Image>, image: &Image) -> Option<String> {
    DECODED.with_borrow_mut(|decoded| {
        if let Some((url, _)) = decoded.get(&id) {
            return Some(url.clone());
        }
        let (url, img) = png_url(image.data.as_deref()?, image.width(), image.height())?;
        decoded.insert(id, (url.clone(), img));
        Some(url)
    })
}

/// The top-left `w`×`h` of `image` (RGBA8, `id`) as a decoded PNG blob URL, built once.
fn cropped_url(id: AssetId<Image>, image: &Image, w: u32, h: u32) -> Option<String> {
    CROPPED.with_borrow_mut(|cropped| {
        if let Some((url, _)) = cropped.get(&(id, w, h)) {
            return Some(url.clone());
        }
        let rgba = image.data.as_deref()?;
        let stride = image.width() as usize * 4;
        let row = w as usize * 4;
        let pixels: Vec<u8> = (0..h as usize)
            .flat_map(|y| &rgba[y * stride..y * stride + row])
            .copied()
            .collect();
        let (url, img) = png_url(&pixels, w, h)?;
        if cropped.len() >= CROPPED_MAX {
            for (url, _) in cropped.drain().map(|(_, v)| v) {
                let _ = web_sys::Url::revoke_object_url(&url);
            }
        }
        cropped.insert((id, w, h), (url.clone(), img));
        Some(url)
    })
}

/// Write `url`'s cursor to the `selector` canvas now, in the style winit writes once its own
/// copy is ready, so the cursor changes with this frame.
fn show_now(selector: &str, url: &str) {
    let canvas = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.query_selector(selector).ok().flatten())
        .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok());
    if let Some(canvas) = canvas {
        let _ = canvas
            .style()
            .set_property("cursor", &format!("url({url}) 0 0, auto"));
    }
}

/// Have the page decode `handles`' images now, ahead of their first showing.
pub(crate) fn preload(world: &World, handles: impl IntoIterator<Item = AssetId<Image>>) {
    let Some(images) = world.get_resource::<Assets<Image>>() else {
        return;
    };
    for id in handles {
        if let Some(image) = images.get(id) {
            let _ = decoded_url(id, image);
        }
    }
}

/// The crop at the window's edge of a `size` cursor; `None` when it fits whole.
fn crop(world: &World, window: Entity, size: (u32, u32)) -> Option<(u32, u32)> {
    let window = world.get::<Window>(window)?;
    let at = window.cursor_position().map(|p| (p.x, p.y));
    edge_crop(at, (window.width(), window.height()), size)
}

/// `mode` with the hardware cursor's crop at the window's edge, so a new crop shows again.
pub(crate) fn mode_key(world: &World, window: Entity, mode: &str) -> String {
    match crop(world, window, (32, 32)).filter(|_| mode == "hw") {
        Some((w, h)) => format!("{mode}@{w}x{h}"),
        None => mode.to_string(),
    }
}

/// The page's cursor for `handle`, whole or cropped at the window's edge under `hw_cursor`, already
/// written to the canvas when the cursor shows; `None` when no URL could be built.
pub(crate) fn icon(
    world: &World,
    window: Entity,
    hw_cursor: bool,
    handle: &Handle<Image>,
) -> Option<CursorIcon> {
    let id = handle.id();
    let image = world.get_resource::<Assets<Image>>()?.get(id)?;
    let cropped = hw_cursor
        .then(|| crop(world, window, (image.width(), image.height())))
        .flatten()
        .and_then(|(w, h)| cropped_url(id, image, w, h));
    let url = cropped.or_else(|| decoded_url(id, image))?;
    let shown = world.get::<CursorOptions>(window).is_none_or(|o| o.visible);
    let canvas = world
        .get::<Window>(window)
        .and_then(|w| w.canvas.as_deref());
    if let Some(canvas) = canvas.filter(|_| shown) {
        show_now(canvas, &url);
    }
    Some(CursorIcon::Custom(CustomCursor::Url(CustomCursorUrl {
        url,
        hotspot: (0, 0),
    })))
}
