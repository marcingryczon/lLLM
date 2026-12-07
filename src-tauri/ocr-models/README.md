# OCR models

PaddleOCR **PP-OCRv6 small** (text detection `det/` and recognition `rec/`, 50 languages incl. Polish),
from Hugging Face `PaddlePaddle/PP-OCRv6_small_det_onnx` and `PaddlePaddle/PP-OCRv6_small_rec_onnx`
(`inference.onnx` + `inference.yml` with the dictionary). License: Apache-2.0 (© PaddlePaddle Authors).

They are compiled into the app (`include_bytes!` in `src/ocr.rs`) and run by `pure-onnx-ocr`
(pure Rust, `tract`), so scanned PDFs are read offline on every platform.

`test-pl.png` — a rendered Polish test page for `ocr.rs` tests.
