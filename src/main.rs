use actix_web::{post, web, App, HttpResponse, HttpServer, Responder};
use base64::{engine::general_purpose::URL_SAFE, Engine as _};
use image::{DynamicImage, GrayImage, ImageFormat};
use rusty_tesseract::{Args, Image};
use serde::Deserialize;
use std::io::Cursor;
use tempfile::NamedTempFile;
use std::io::Write;

#[derive(Deserialize)]
struct CaptchaRequest {
    imgstring: String,
}

/// Decode the imgstring sent by the app.
/// The app does: URL_SAFE.encode(captcha_data.as_bytes())
/// where captcha_data is a full data URI like:
///   "data:image/png;base64,iVBORw0KGgo..."
/// So we: base64-decode → get the data URI string → strip the prefix → base64-decode again → raw image bytes
fn decode_image_bytes(imgstring: &str) -> Option<Vec<u8>> {
    // Step 1: URL-safe base64 decode → get the data URI string
    let data_uri_bytes = URL_SAFE.decode(imgstring).ok()?;
    let data_uri = String::from_utf8(data_uri_bytes).ok()?;

    // Step 2: Strip the "data:image/...;base64," prefix
    let base64_part = data_uri.split(',').nth(1)?;

    // Step 3: Standard base64 decode → raw image bytes
    base64::engine::general_purpose::STANDARD
        .decode(base64_part)
        .ok()
}

/// Preprocess the image for better OCR accuracy on VTOP's distorted captcha:
/// 1. Convert to grayscale (removes color noise)
/// 2. Increase contrast
/// 3. Binarize (pure black & white)
fn preprocess(img: DynamicImage) -> GrayImage {
    let gray = img.to_luma8();
    let (w, h) = gray.dimensions();
    let mut out = GrayImage::new(w, h);

    // Adaptive thresholding: pixels brighter than 128 → white, else → black
    for y in 0..h {
        for x in 0..w {
            let p = gray.get_pixel(x, y).0[0];
            // Invert + threshold: dark letters on light background → white letters on black
            let val = if p > 128 { 255u8 } else { 0u8 };
            out.put_pixel(x, y, image::Luma([val]));
        }
    }
    out
}

#[post("/captcha")]
async fn solve_captcha(body: web::Json<CaptchaRequest>) -> impl Responder {
    // 1. Decode the image
    let raw_bytes = match decode_image_bytes(&body.imgstring) {
        Some(b) => b,
        None => return HttpResponse::BadRequest().body("invalid imgstring"),
    };

    // 2. Load image
    let img = match image::load_from_memory(&raw_bytes) {
        Ok(i) => i,
        Err(_) => return HttpResponse::UnprocessableEntity().body("cannot decode image"),
    };

    // 3. Preprocess
    let processed = preprocess(img);

    // 4. Save to temp PNG file (Tesseract works best with PNG)
    let mut tmp = match NamedTempFile::with_suffix(".png") {
        Ok(f) => f,
        Err(_) => return HttpResponse::InternalServerError().body("tempfile error"),
    };

    let mut png_bytes: Vec<u8> = Vec::new();
    if image::DynamicImage::ImageLuma8(processed)
        .write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
        .is_err()
    {
        return HttpResponse::InternalServerError().body("png encode error");
    }

    if tmp.write_all(&png_bytes).is_err() {
        return HttpResponse::InternalServerError().body("write error");
    }

    // 5. Run Tesseract OCR
    let tess_img = match Image::from_path(tmp.path()) {
        Ok(i) => i,
        Err(_) => return HttpResponse::InternalServerError().body("tesseract image error"),
    };

    let args = Args {
        // psm 8 = single word, whitelist = only captcha chars
        config_variables: std::collections::HashMap::from([
            (
                "tessedit_char_whitelist".to_string(),
                "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789abcdefghijklmnopqrstuvwxyz".to_string(),
            ),
        ]),
        psm: Some(8),
        ..Default::default()
    };

    match rusty_tesseract::image_to_string(&tess_img, &args) {
        Ok(text) => {
            // Clean: remove whitespace/newlines
            let result = text.trim().replace('\n', "").replace(' ', "");
            HttpResponse::Ok().content_type("text/plain").body(result)
        }
        Err(_) => HttpResponse::InternalServerError().body("ocr failed"),
    }
}

#[post("/health")]
async fn health() -> impl Responder {
    HttpResponse::Ok().body("ok")
}

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    let port: u16 = std::env::var("PORT")
        .unwrap_or_else(|_| "8080".to_string())
        .parse()
        .unwrap_or(8080);

    println!("Server running on port {port}");

    HttpServer::new(|| {
        App::new()
            .service(solve_captcha)
            .service(health)
    })
    .bind(("0.0.0.0", port))?
    .run()
    .await
}
