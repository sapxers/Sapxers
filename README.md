# sapxers

A fast OCR relay API built with Rust and Actix-web.

## API

**POST** `/captcha`

```json
{ "imgstring": "<base64-url-safe encoded image data URI>" }
```

**Response:** `200 OK` — plain text OCR result

## Deploy

[![Deploy on Railway](https://railway.app/button.svg)](https://railway.app)

Requires Tesseract OCR (included in Dockerfile).
