#!/usr/bin/env python3
"""Cuts a PDF or a photo from a stranger into page images, inside the file sandbox.

    file_tool.py split --pdf /in/source.pdf --out /out --dpi 150 --max-pages 600 \
        --max-page-points 2000 --deadline-secs 590
    file_tool.py image --image /in/source.img --out /out --max-image-bytes 5242880 \
        --deadline-secs 590

Writes, for every page N: pNNN.jpg (the original page), pNNNc.png (a copy with the boxes of QR
codes painted white, only when a page has QR codes), pNNN.txt (the text layer, only for a page
that has one) and result.json. A photo (PNG, JPEG or WebP) is one page: it is turned upright by
its EXIF orientation, else by the orientation Tesseract reports when it is sure, else it stays
as it is and the page says `rotation_unsure`. Prints nothing on success.
On failure prints one line, a code, and exits with:
  10 corrupt, unreadable or encrypted      11 too many pages or a page too big
  12 own deadline passed                   13 a photo too small or not an image
  1  anything else

The text of a page and the payload of a QR code never leave this process: result.json holds
digit tokens of the page margins, numbers and boxes only. The text layer goes to its own file,
never to result.json or the output line.

Programs run as separate processes (never linked): Poppler (GPL-2.0/3.0), ZBar (LGPL-2.1),
Tesseract (Apache-2.0). Pillow (HPND) is imported only by the photo path.
"""

import argparse
import ctypes
import json
import os
import re
import struct
import subprocess
import sys
import threading
import time
import zlib
from concurrent.futures import ThreadPoolExecutor

EXIT_OK = 0
EXIT_INTERNAL = 1
EXIT_CORRUPT = 10
EXIT_TOO_LARGE = 11
EXIT_TIMEOUT = 12
EXIT_IMAGE = 13

BOTTOM_BAND = (0.82, 1.0)
TOP_BAND = (0.0, 0.12)
BAND_DPI = 300
QR_PAD_PX = 8
TEXT_MIN_CHARS = 20
MAX_TEXT_BYTES = 100 * 1024
MIN_IMAGE_SIDE = 600
MAX_IMAGE_SIDE = 2400
MAX_IMAGE_PIXELS = 100_000_000
OSD_MAX_SIDE = 1600
OSD_MIN_CONFIDENCE = 2.0
JPEG_QUALITIES = (85, 75, 65)
SMALLER_DPIS = (110, 80)
THREADS = 2
MAX_RESULT_BYTES = 1 << 20
# Sparse text first; a lone digit in a wide empty band is found only by the block mode.
OCR_MODES = ("11", "6")
TOKEN = re.compile(r"[1-9][0-9]{0,3}")


class ToolError(Exception):
    def __init__(self, code, exit_code):
        super().__init__(code)
        self.code = code
        self.exit_code = exit_code


def corrupt():
    return ToolError("FILE_CORRUPT", EXIT_CORRUPT)


def too_large():
    return ToolError("INPUT_TOO_LARGE", EXIT_TOO_LARGE)


def timed_out():
    return ToolError("FILE_TIMEOUT", EXIT_TIMEOUT)


def unreadable_image():
    return ToolError("IMAGE_UNREADABLE", EXIT_IMAGE)


class Deadline:
    def __init__(self, seconds):
        self.end = time.monotonic() + seconds

    def remaining(self):
        left = self.end - time.monotonic()
        if left <= 0:
            raise timed_out()
        return left


CHILD_ENV = {
    "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
    "HOME": "/tmp",
    "LANG": "C.UTF-8",
    "OMP_THREAD_LIMIT": "1",
}


def run(deadline, args, check=True):
    """Runs a program with the time left; returns (exit code, stdout bytes)."""
    try:
        done = subprocess.run(
            args,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            timeout=deadline.remaining(),
            env=CHILD_ENV,
            check=False,
        )
    except subprocess.TimeoutExpired:
        raise timed_out() from None
    except OSError:
        raise ToolError("INTERNAL", EXIT_INTERNAL) from None
    return done.returncode, done.stdout


def parse_info(text):
    """Page count (or None) and whether the file is encrypted, from `pdfinfo`."""
    pages = None
    encrypted = False
    for line in text.splitlines():
        key, _, value = line.partition(":")
        value = value.strip()
        if key == "Pages" and value.isdigit():
            pages = int(value)
        elif key == "Encrypted" and value.startswith("yes"):
            encrypted = True
    return pages, encrypted


PAGE_SIZE = re.compile(r"^Page\s+(\d+) size:\s+([0-9.]+) x ([0-9.]+) pts")
PAGE_ROT = re.compile(r"^Page\s+(\d+) rot:\s+(\d+)")


def parse_pages(text):
    """Sizes in points and rotations by page number, from `pdfinfo -f 1 -l N`."""
    sizes = {}
    rotations = {}
    for line in text.splitlines():
        match = PAGE_SIZE.match(line)
        if match:
            sizes[int(match.group(1))] = (float(match.group(2)), float(match.group(3)))
            continue
        match = PAGE_ROT.match(line)
        if match:
            rotations[int(match.group(1))] = int(match.group(2))
    return sizes, rotations


def band_tokens(text):
    """Distinct whole tokens of 1 to 4 digits without a leading zero, in order."""
    found = []
    for token in text.split():
        if TOKEN.fullmatch(token) and token not in found:
            found.append(token)
    return found


def bounding_box(points):
    """(x0, y0, x1, y1) around corner points [(x, y), ...], or None for no point."""
    if not points:
        return None
    xs = [x for x, _ in points]
    ys = [y for _, y in points]
    return (min(xs), min(ys), max(xs), max(ys))


ZBAR_QRCODE = 64
ZBAR_CFG_ENABLE = 0
Y800 = ord("Y") | ord("8") << 8 | ord("0") << 16 | ord("0") << 24


def load_zbar():
    try:
        lib = ctypes.CDLL("libzbar.so.0")
    except OSError:
        raise ToolError("INTERNAL", EXIT_INTERNAL) from None
    pointer = ctypes.c_void_p
    lib.zbar_image_scanner_create.restype = pointer
    lib.zbar_image_scanner_set_config.argtypes = [pointer, ctypes.c_int, ctypes.c_int, ctypes.c_int]
    lib.zbar_image_scanner_destroy.argtypes = [pointer]
    lib.zbar_image_create.restype = pointer
    lib.zbar_image_destroy.argtypes = [pointer]
    lib.zbar_image_set_format.argtypes = [pointer, ctypes.c_ulong]
    lib.zbar_image_set_size.argtypes = [pointer, ctypes.c_uint, ctypes.c_uint]
    lib.zbar_image_set_data.argtypes = [pointer, ctypes.c_char_p, ctypes.c_ulong, pointer]
    lib.zbar_scan_image.argtypes = [pointer, pointer]
    lib.zbar_image_first_symbol.argtypes = [pointer]
    lib.zbar_image_first_symbol.restype = pointer
    lib.zbar_symbol_next.argtypes = [pointer]
    lib.zbar_symbol_next.restype = pointer
    lib.zbar_symbol_get_type.argtypes = [pointer]
    lib.zbar_symbol_get_loc_size.argtypes = [pointer]
    lib.zbar_symbol_get_loc_size.restype = ctypes.c_uint
    lib.zbar_symbol_get_loc_x.argtypes = [pointer, ctypes.c_uint]
    lib.zbar_symbol_get_loc_y.argtypes = [pointer, ctypes.c_uint]
    return lib


def zbar_qr_boxes(lib, gray, width, height):
    """Bounding boxes of the QR codes of an 8-bit gray image. Only the corners of a code are
    asked for: its payload is never read, so it cannot be kept, logged or followed."""
    scanner = lib.zbar_image_scanner_create()
    image = lib.zbar_image_create()
    try:
        lib.zbar_image_scanner_set_config(scanner, 0, ZBAR_CFG_ENABLE, 0)
        lib.zbar_image_scanner_set_config(scanner, ZBAR_QRCODE, ZBAR_CFG_ENABLE, 1)
        lib.zbar_image_set_format(image, Y800)
        lib.zbar_image_set_size(image, width, height)
        lib.zbar_image_set_data(image, gray, len(gray), None)
        if lib.zbar_scan_image(scanner, image) <= 0:
            return []
        boxes = []
        symbol = lib.zbar_image_first_symbol(image)
        while symbol:
            if lib.zbar_symbol_get_type(symbol) == ZBAR_QRCODE:
                count = lib.zbar_symbol_get_loc_size(symbol)
                points = [
                    (lib.zbar_symbol_get_loc_x(symbol, i), lib.zbar_symbol_get_loc_y(symbol, i))
                    for i in range(count)
                ]
                box = bounding_box(points)
                if box is not None:
                    boxes.append(box)
            symbol = lib.zbar_symbol_next(symbol)
        return boxes
    finally:
        lib.zbar_image_destroy(image)
        lib.zbar_image_scanner_destroy(scanner)


def pad_box(box, pad, width, height):
    x0, y0, x1, y1 = box
    return (max(0, x0 - pad), max(0, y0 - pad), min(width, x1 + pad), min(height, y1 + pad))


def permille(box, width, height):
    """The box as integers in a thousandth of the page, rounded outwards: (x, y, w, h)."""
    x0, y0, x1, y1 = box
    px0 = (x0 * 1000) // width
    py0 = (y0 * 1000) // height
    px1 = -((-x1 * 1000) // width)
    py1 = -((-y1 * 1000) // height)
    return (px0, py0, min(1000, px1) - px0, min(1000, py1) - py0)


def permille_to_pixels(box, width, height):
    """The pixel rectangle (x0, y0, x1, y1) that covers a per-mille box."""
    x, y, w, h = box
    x0 = (x * width) // 1000
    y0 = (y * height) // 1000
    x1 = -((-(x + w) * width) // 1000)
    y1 = -((-(y + h) * height) // 1000)
    return (x0, y0, min(width, x1), min(height, y1))


def paint_white(pixels, width, height, rect, channels=3):
    x0, y0, x1, y1 = rect
    x0, y0 = max(0, x0), max(0, y0)
    x1, y1 = min(width, x1), min(height, y1)
    if x1 <= x0 or y1 <= y0:
        return
    white = b"\xff" * ((x1 - x0) * channels)
    for y in range(y0, y1):
        start = (y * width + x0) * channels
        pixels[start : start + len(white)] = white


def read_pnm(data, magic, channels):
    """(width, height, pixel bytes) of a binary PNM with 8 bits: P6 colour or P5 gray."""
    match = re.match(rb"P" + magic + rb"\s+(\d+)\s+(\d+)\s+255\s", data)
    if not match:
        raise corrupt()
    width, height = int(match.group(1)), int(match.group(2))
    pixels = data[match.end() :]
    if width < 1 or height < 1 or len(pixels) != width * height * channels:
        raise corrupt()
    return width, height, pixels


def read_ppm(data):
    return read_pnm(data, b"6", 3)


def read_pgm(data):
    return read_pnm(data, b"5", 1)


def jpeg_size(data):
    """(width, height) from the first frame header of a JPEG."""
    if data[:2] != b"\xff\xd8":
        raise corrupt()
    position = 2
    while position + 9 < len(data):
        if data[position] != 0xFF:
            position += 1
            continue
        marker = data[position + 1]
        if marker in (0xD8, 0x01) or 0xD0 <= marker <= 0xD7 or marker == 0xFF:
            position += 1 if marker == 0xFF else 2
            continue
        (length,) = struct.unpack(">H", data[position + 2 : position + 4])
        if marker in (0xC0, 0xC1, 0xC2, 0xC3, 0xC5, 0xC6, 0xC7, 0xC9, 0xCA, 0xCB, 0xCD, 0xCE, 0xCF):
            height, width = struct.unpack(">HH", data[position + 5 : position + 9])
            if width < 1 or height < 1:
                raise corrupt()
            return width, height
        position += 2 + length
    raise corrupt()


def encode_png(width, height, pixels, channels=3):
    stride = width * channels
    rows = b"".join(b"\x00" + pixels[y * stride : (y + 1) * stride] for y in range(height))

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    header = struct.pack(">IIBBBBB", width, height, 8, 2 if channels == 3 else 0, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(rows, 6))
        + chunk(b"IEND", b"")
    )


def has_text_layer(text):
    """Whether the text of a page is a real text layer: enough characters that are not spaces."""
    return sum(1 for char in text if not char.isspace()) >= TEXT_MIN_CHARS


def clip_text(text):
    """The text as UTF-8 bytes, at most MAX_TEXT_BYTES, never cut inside a character."""
    data = text.replace("\x00", "").encode("utf-8")
    if len(data) <= MAX_TEXT_BYTES:
        return data
    return data[:MAX_TEXT_BYTES].decode("utf-8", "ignore").encode("utf-8")


def write_atomic(path, data):
    temporary = path + ".tmp"
    with open(temporary, "wb") as handle:
        handle.write(data)
    os.replace(temporary, path)


class Job:
    def __init__(self, options):
        self.options = options
        self.deadline = Deadline(options.deadline_secs)
        self.pdf = options.pdf
        self.out = options.out
        self.lock = threading.Lock()
        self.done = 0
        self.total = 0
        self.zbar = load_zbar()

    def info(self):
        code, out = run(self.deadline, ["pdfinfo", self.pdf])
        if code != 0:
            raise corrupt()
        pages, encrypted = parse_info(out.decode("utf-8", "replace"))
        if encrypted or pages is None or pages < 1:
            raise corrupt()
        if pages > self.options.max_pages:
            raise too_large()
        code, out = run(self.deadline, ["pdfinfo", "-f", "1", "-l", str(pages), self.pdf])
        if code != 0:
            raise corrupt()
        sizes, rotations = parse_pages(out.decode("utf-8", "replace"))
        for page in range(1, pages + 1):
            if page not in sizes:
                raise corrupt()
            width, height = sizes[page]
            if width <= 0 or height <= 0:
                raise corrupt()
            if max(width, height) > self.options.max_page_points:
                raise too_large()
        return pages, rotations

    def render(self, page, dpi, name, extra):
        base = os.path.join(self.out if name.startswith("p") else "/tmp", name)
        args = ["pdftoppm", "-r", str(dpi), "-f", str(page), "-l", str(page), "-singlefile"]
        code, _ = run(self.deadline, args + extra + [self.pdf, base])
        if code != 0:
            raise corrupt()
        return base

    def read_file(self, path):
        try:
            with open(path, "rb") as handle:
                return handle.read()
        except OSError:
            raise corrupt() from None

    def band(self, page, width_px, height_px, fraction, qr_boxes):
        """Digit tokens in a horizontal band of the page, read at 300 dpi with the QR codes of
        the page painted white (a QR code reads as a string of digits)."""
        scale = BAND_DPI / self.options.dpi
        full_h = int(height_px * scale)
        full_w = int(width_px * scale)
        top = int(full_h * fraction[0])
        bottom = int(full_h * fraction[1])
        name = "band%d_%d" % (page, int(fraction[0] * 100))
        base = self.render(
            page,
            BAND_DPI,
            name,
            ["-gray", "-x", "0", "-y", str(top), "-W", str(full_w + 8), "-H", str(bottom - top + 8)],
        )
        pgm_path = base + ".pgm"
        image = base + ".png"
        try:
            width, height, pixels = read_pgm(self.read_file(pgm_path))
            canvas = bytearray(pixels)
            for box in qr_boxes:
                x0, y0, x1, y1 = permille_to_pixels(box, width, full_h)
                paint_white(canvas, width, height, (x0, y0 - top, x1, y1 - top), 1)
            write_atomic(image, encode_png(width, height, bytes(canvas), 1))
            tokens = []
            for psm in OCR_MODES:
                code, out = run(
                    self.deadline,
                    ["tesseract", image, "stdout", "--psm", psm, "-c", "tessedit_char_whitelist=0123456789"],
                )
                if code != 0:
                    raise ToolError("INTERNAL", EXIT_INTERNAL)
                tokens = band_tokens(out.decode("utf-8", "replace"))
                if tokens:
                    break
        finally:
            for path in (pgm_path, image):
                try:
                    os.unlink(path)
                except OSError:
                    pass
        return tokens

    def page_text(self, page):
        """The text layer of a page, laid out as printed, or "" when it has none."""
        code, out = run(
            self.deadline,
            ["pdftotext", "-layout", "-f", str(page), "-l", str(page), "-q", self.pdf, "-"],
        )
        if code != 0:
            return ""
        text = out.decode("utf-8", "replace")
        return text if has_text_layer(text) else ""

    def find_qr(self, page):
        """Boxes of the QR codes of a page, in pixels of its 150 dpi render."""
        base = self.render(page, self.options.dpi, "g%d" % page, ["-gray"])
        path = base + ".pgm"
        try:
            width, height, gray = read_pgm(self.read_file(path))
        finally:
            try:
                os.unlink(path)
            except OSError:
                pass
        return width, height, zbar_qr_boxes(self.zbar, bytes(gray), width, height)

    def clean_copy(self, page, boxes):
        """Writes pNNNc.png: the page with the QR boxes painted white. Smaller renders are
        tried when the PNG would be too big for a model."""
        limit = self.options.max_image_bytes
        for dpi in (self.options.dpi,) + SMALLER_DPIS:
            base = self.render(page, dpi, "q%d_%d" % (page, dpi), [])
            ppm_path = base + ".ppm"
            try:
                width, height, pixels = read_ppm(self.read_file(ppm_path))
            finally:
                try:
                    os.unlink(ppm_path)
                except OSError:
                    pass
            canvas = bytearray(pixels)
            for box in boxes:
                paint_white(canvas, width, height, permille_to_pixels(box, width, height))
            png = encode_png(width, height, bytes(canvas))
            if len(png) <= limit:
                write_atomic(os.path.join(self.out, "p%03dc.png" % page), png)
                return True
        raise too_large()

    def page(self, page, rotation):
        base = self.render(
            page,
            self.options.dpi,
            "p%03d" % page,
            ["-jpeg", "-jpegopt", "quality=85"],
        )
        image_path = base + ".jpg"
        width, height = jpeg_size(self.read_file(image_path))
        text = self.page_text(page)
        has_text = text != ""
        if has_text:
            write_atomic(os.path.join(self.out, "p%03d.txt" % page), clip_text(text))
        qr_width, qr_height, found = self.find_qr(page)
        if (qr_width, qr_height) != (width, height):
            raise corrupt()
        padded = [pad_box(box, QR_PAD_PX, width, height) for box in found]
        boxes = [permille(box, width, height) for box in padded]
        bottom = self.band(page, width, height, BOTTOM_BAND, boxes)
        top = self.band(page, width, height, TOP_BAND, boxes)
        clean = False
        if boxes:
            clean = self.clean_copy(page, boxes)
        self.progress()
        return {
            "n": page,
            "rotation": rotation,
            "has_text": has_text,
            "bottom": bottom,
            "top": top,
            "qr": [{"x": x, "y": y, "w": w, "h": h} for (x, y, w, h) in boxes],
            "clean": clean,
        }

    def progress(self):
        with self.lock:
            self.done += 1
            percent = min(100, (self.done * 100) // max(1, self.total))
            try:
                write_atomic(os.path.join(self.out, "progress"), str(percent).encode())
            except OSError:
                pass

    def split(self):
        pages, rotations = self.info()
        self.total = pages
        with ThreadPoolExecutor(max_workers=THREADS) as pool:
            futures = [pool.submit(self.page, page, rotations.get(page, 0)) for page in range(1, pages + 1)]
            try:
                results = [future.result() for future in futures]
            except BaseException:
                for future in futures:
                    future.cancel()
                raise
        data = json.dumps({"pages_total": pages, "pages": results}, separators=(",", ":")).encode()
        if len(data) > MAX_RESULT_BYTES:
            raise too_large()
        write_atomic(os.path.join(self.out, "result.json"), data)


EXIF_ORIENTATION = 0x0112
# Degrees clockwise that the EXIF orientation value turns a photo (a mirrored value is the
# nearest turn).
EXIF_ROTATION = {1: 0, 2: 0, 3: 180, 4: 180, 5: 270, 6: 90, 7: 90, 8: 270}
OSD_ROTATE = re.compile(r"^Rotate:\s+(\d+)\s*$", re.MULTILINE)
OSD_CONFIDENCE = re.compile(r"^Orientation confidence:\s+([0-9.]+)\s*$", re.MULTILINE)


def parse_osd(text):
    """(degrees clockwise to turn the page upright, confidence) from `tesseract --psm 0`, or
    None when the output has no usable answer."""
    turn = OSD_ROTATE.search(text)
    confidence = OSD_CONFIDENCE.search(text)
    if not turn or not confidence:
        return None
    degrees = int(turn.group(1))
    if degrees not in (0, 90, 180, 270):
        return None
    try:
        return degrees, float(confidence.group(1))
    except ValueError:
        return None


def turn_clockwise(image, degrees):
    from PIL import Image

    methods = {
        0: None,
        90: Image.Transpose.ROTATE_270,
        180: Image.Transpose.ROTATE_180,
        270: Image.Transpose.ROTATE_90,
    }
    method = methods[degrees]
    return image if method is None else image.transpose(method)


def to_rgb(image):
    """The image on a white ground, 8 bits and 3 channels."""
    from PIL import Image

    if image.mode in ("RGBA", "LA", "P"):
        image = image.convert("RGBA")
        ground = Image.new("RGB", image.size, (255, 255, 255))
        ground.paste(image, mask=image.getchannel("A"))
        return ground
    return image.convert("RGB")


def osd_degrees(deadline, image, work):
    """Asks Tesseract which way a photo without EXIF is turned. None when it is not sure."""
    sample = image.convert("L")
    if max(sample.size) > OSD_MAX_SIDE:
        sample.thumbnail((OSD_MAX_SIDE, OSD_MAX_SIDE))
    path = os.path.join(work, "osd.png")
    sample.save(path, "PNG")
    code, out = run(deadline, ["tesseract", path, "stdout", "--psm", "0"])
    if code != 0:
        return None
    found = parse_osd(out.decode("utf-8", "replace"))
    if found is None or found[1] < OSD_MIN_CONFIDENCE:
        return None
    return found[0]


def straighten(deadline, image, work, osd=osd_degrees):
    """(upright image, degrees clockwise applied, whether the turn is unsure)."""
    orientation = None
    try:
        orientation = image.getexif().get(EXIF_ORIENTATION)
    except Exception:
        orientation = None
    if orientation in EXIF_ROTATION:
        from PIL import ImageOps

        return ImageOps.exif_transpose(image), EXIF_ROTATION[orientation], False
    degrees = osd(deadline, image, work)
    if degrees is None:
        return image, 0, True
    return turn_clockwise(image, degrees), degrees, False


def encode_jpeg(image, limit):
    """JPEG bytes of at most `limit`: lower quality first, then a smaller picture."""
    import io

    picture = image
    if max(picture.size) > MAX_IMAGE_SIDE:
        picture = picture.copy()
        picture.thumbnail((MAX_IMAGE_SIDE, MAX_IMAGE_SIDE))
    for _ in range(6):
        for quality in JPEG_QUALITIES:
            buffer = io.BytesIO()
            picture.save(buffer, "JPEG", quality=quality)
            if buffer.tell() <= limit:
                return buffer.getvalue()
        picture = picture.resize((max(1, picture.width * 4 // 5), max(1, picture.height * 4 // 5)))
    raise too_large()


def split_image(options, osd=osd_degrees):
    """Makes the one page of a photo: p001.jpg and result.json in options.out."""
    import tempfile

    from PIL import Image

    deadline = Deadline(options.deadline_secs)
    Image.MAX_IMAGE_PIXELS = MAX_IMAGE_PIXELS
    try:
        with open(options.image, "rb") as handle:
            data = handle.read()
    except OSError:
        raise unreadable_image() from None
    try:
        import io

        image = Image.open(io.BytesIO(data))
        if image.format not in ("PNG", "JPEG", "WEBP"):
            raise unreadable_image()
        image.load()
    except ToolError:
        raise
    except Exception:
        raise unreadable_image() from None
    if min(image.size) < MIN_IMAGE_SIDE:
        raise unreadable_image()
    with tempfile.TemporaryDirectory(dir="/tmp") as work:
        upright, rotation, unsure = straighten(deadline, image, work, osd)
    page = to_rgb(upright)
    write_atomic(os.path.join(options.out, "p001.jpg"), encode_jpeg(page, options.max_image_bytes))
    result = {
        "pages_total": 1,
        "pages": [
            {
                "n": 1,
                "rotation": rotation,
                "has_text": False,
                "bottom": [],
                "top": [],
                "qr": [],
                "clean": False,
                "rotation_unsure": unsure,
            }
        ],
    }
    write_atomic(
        os.path.join(options.out, "result.json"), json.dumps(result, separators=(",", ":")).encode()
    )


def main(argv):
    parser = argparse.ArgumentParser(description="Cut a PDF into page images (file sandbox).")
    sub = parser.add_subparsers(dest="command", required=True)
    split = sub.add_parser("split", help="split a PDF into page images")
    split.add_argument("--pdf", required=True)
    split.add_argument("--out", required=True)
    split.add_argument("--dpi", type=int, default=150)
    split.add_argument("--max-pages", type=int, default=600)
    split.add_argument("--max-page-points", type=int, default=2000)
    split.add_argument("--max-image-bytes", type=int, default=5 * 1048576)
    split.add_argument("--deadline-secs", type=int, default=590)
    photo = sub.add_parser("image", help="make the one page of a photo")
    photo.add_argument("--image", required=True)
    photo.add_argument("--out", required=True)
    photo.add_argument("--max-image-bytes", type=int, default=5 * 1048576)
    photo.add_argument("--deadline-secs", type=int, default=590)
    options = parser.parse_args(argv)
    try:
        if options.command == "image":
            split_image(options)
        else:
            Job(options).split()
    except ToolError as error:
        print(error.code)
        return error.exit_code
    except Exception:
        print("INTERNAL")
        return EXIT_INTERNAL
    return EXIT_OK


if __name__ == "__main__":
    code = main(sys.argv[1:])
    sys.stdout.flush()
    os._exit(code)
