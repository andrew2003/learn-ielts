# The file sandbox: programs that open files from strangers. Run with no network, a read-only
# root, no capabilities and hard limits (see src/sandbox/docker.rs). The programs below run as
# separate processes and are never linked into the service:
#   Poppler (GPL-2.0/3.0), ZBar (LGPL-2.1), Tesseract (Apache-2.0), Python (PSF), and Pillow
#   (HPND, Debian package python3-pil), which only the photo path of the tool imports.
FROM debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e

RUN apt-get update \
    && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
        poppler-utils tesseract-ocr tesseract-ocr-eng zbar-tools python3-minimal libpython3-stdlib python3-pil \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 10001 --no-create-home --shell /usr/sbin/nologin sandbox

COPY file_tool.py /opt/file-tool/file_tool.py

USER sandbox
ENV HOME=/tmp LANG=C.UTF-8 PYTHONDONTWRITEBYTECODE=1
