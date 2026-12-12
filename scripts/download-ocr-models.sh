#!/usr/bin/env bash
# Download the ocrs text detection/recognition models into assets/ocr/.
# CI runs every scripts/download-*.sh automatically when it exists.
#
# The URLs mirror ocrs' own examples/download-models.sh; they are not a
# long-term-stable CDN. Override OCRS_MODELS_BASE to host your own mirrors.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
out="$here/../assets/ocr"
base="${OCRS_MODELS_BASE:-https://ocrs-models.s3-accelerate.amazonaws.com}"

mkdir -p "$out"
for model in text-detection.onnx text-recognition.onnx; do
  if [ -f "$out/$model" ]; then
    echo "already present: $model"
    continue
  fi
  echo "downloading $model"
  curl -fL --retry 3 --retry-delay 2 -o "$out/$model" "$base/$model"
done
echo "OCR models ready in $out"
