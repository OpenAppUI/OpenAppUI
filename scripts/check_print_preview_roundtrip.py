#!/usr/bin/env python3
"""Inspect native PrintPreview test exports with Poppler and compare page ink.

Generate inputs with the existing example test, setting
OPENAPP_PRINT_PREVIEW_ROUNDTRIP to an output directory, then pass that directory.
This is verification only: production pagination/rendering remains in OpenApp.
Requires Poppler (pdftotext, pdftoppm) and Pillow.
"""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import xml.etree.ElementTree as ET

from PIL import Image, ImageChops, ImageFilter


def ink(image):
    return image.convert("L").point(lambda v: 255 if v < 200 else 0)


def count(mask):
    return sum(mask.histogram()[1:])


def compare(native, decoded):
    with Image.open(native) as a, Image.open(decoded) as b:
        if a.size != b.size:
            return {"passed": False, "native_size": a.size, "pdf_size": b.size}
        a, b = ink(a), ink(b)
        abox, bbox = a.getbbox(), b.getbbox()
        if abox is None or bbox is None:
            return {"passed": False, "reason": "expected nonempty page ink"}
        # Independent rasterizers differ at glyph edges. Require the ink bounds
        # to agree within one pixel, and >=99% of each ink mask to be within one
        # pixel of the other. Text equality is independently checked below.
        amiss = count(ImageChops.subtract(a, b.filter(ImageFilter.MaxFilter(3)))) / count(a)
        bmiss = count(ImageChops.subtract(b, a.filter(ImageFilter.MaxFilter(3)))) / count(b)
        delta = max(abs(x - y) for x, y in zip(abox, bbox))
        return {"passed": delta <= 1 and amiss <= 0.01 and bmiss <= 0.01,
                "size": a.size, "native_ink_bbox": abox, "pdf_ink_bbox": bbox,
                "max_bbox_delta_px": delta, "native_ink_outside_pdf_1px": amiss,
                "pdf_ink_outside_native_1px": bmiss}


def inspect(root):
    source = json.loads((root / "cases.json").read_text())
    expected_body = " ".join((root / "body.txt").read_text().split())
    cases = []
    for spec in source["cases"]:
        name, sizes = spec["name"], spec["sizes"]
        pdf = root / f"{name}.pdf"
        text_path, bbox_path = root / f"{name}-text.txt", root / f"{name}-bbox.html"
        subprocess.run(["pdftotext", "-layout", str(pdf), str(text_path)], check=True)
        subprocess.run(["pdftotext", "-bbox", str(pdf), str(bbox_path)], check=True)
        subprocess.run(["pdftoppm", "-r", "72", "-png", str(pdf), str(root / f"{name}-pdf")], check=True)
        pages = text_path.read_text().split("\f")
        if pages[-1].strip() == "":
            pages.pop()
        body, headers = [], 0
        for page in pages:
            lines = page.splitlines()
            for line in lines:
                if " ".join(line.split()) == "OPENAPP / PRINT PREVIEW":
                    headers += 1
                else:
                    body.append(line)
        xml_pages = [p for p in ET.parse(bbox_path).iter() if p.tag.rsplit("}", 1)[-1] == "page"]
        actual_sizes = [[float(p.attrib["width"]), float(p.attrib["height"])] for p in xml_pages]
        dimensions_ok = len(actual_sizes) == len(sizes) and all(
            abs(a - b) < 0.01 for aa, bb in zip(actual_sizes, sizes) for a, b in zip(aa, bb))
        text_ok = " ".join(" ".join(body).split()) == expected_body
        images = []
        for page in range(1, len(sizes) + 1):
            images.append(compare(root / f"{name}-native-{page}.png", root / f"{name}-pdf-{page}.png"))
        case = {"name": name, "page_count": len(pages), "headers": headers,
                "expected_sizes_points": sizes, "decoded_sizes_points": actual_sizes,
                "text_equal": text_ok, "dimensions_equal": dimensions_ok, "pages": images}
        case["passed"] = (len(pages) == len(sizes) == headers and text_ok and dimensions_ok
                          and all(p["passed"] for p in images))
        cases.append(case)
    report = {"passed": all(c["passed"] for c in cases), "raster_dpi": 72,
              "ink_threshold": 200, "edge_tolerance_px": 1, "max_unmatched_ink_fraction": 0.01,
              "cases": cases,
              "restored_pdf_bytes_equal": (root / "portrait.pdf").read_bytes() == (root / "restored.pdf").read_bytes(),
              "sha256": {p.name: hashlib.sha256(p.read_bytes()).hexdigest()
                         for p in sorted(root.iterdir()) if p.is_file() and p.name != "roundtrip.json"}}
    (root / "roundtrip.json").write_text(json.dumps(report, indent=2) + "\n")
    for c in cases:
        worst = max(max(p.get("native_ink_outside_pdf_1px", 1),
                        p.get("pdf_ink_outside_native_1px", 1)) for p in c["pages"])
        print(f"{c['name']}: {'PASS' if c['passed'] else 'FAIL'}, "
              f"{c['page_count']} pages, text={c['text_equal']}, paper={c['dimensions_equal']}, "
              f"worst unmatched ink={worst:.4%}")
    return report["passed"]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    raise SystemExit(0 if inspect(args.directory) else 1)
