"""Regenerates the icons from assets/logo/camgrove.svg.

Needs rsvg-convert (in Windows, the one of WSL is used) and Pillow. Writes:
  assets/logo/camgrove.ico        icon of the Windows programs (16-256 px)
  assets/logo/camgrove-64.rgba    64x64 RGBA pixels for the window
  assets/logo/camgrove-512.png    for the README and the stores

The adaptive icon of Android is vector XML (android/app/src/main/res) and repeats the shapes by hand.
"""

import io
import pathlib
import shutil
import subprocess

from PIL import Image

LOGO = pathlib.Path(__file__).resolve().parent.parent / "assets" / "logo"
TOOL = ["rsvg-convert"] if shutil.which("rsvg-convert") else ["wsl", "-e", "rsvg-convert"]


def render(size: int) -> Image.Image:
    drawn = subprocess.run(
        [*TOOL, "-w", str(size), "-h", str(size)],
        input=(LOGO / "camgrove.svg").read_bytes(),
        check=True,
        capture_output=True,
    )
    return Image.open(io.BytesIO(drawn.stdout)).convert("RGBA")


def main() -> None:
    sizes = [16, 24, 32, 48, 64, 128, 256]
    images = [render(s) for s in sizes]
    # BMP inside: the small sizes in PNG are not understood everywhere.
    images[-1].save(
        LOGO / "camgrove.ico", sizes=[(s, s) for s in sizes], append_images=images[:-1], bitmap_format="bmp"
    )
    (LOGO / "camgrove-64.rgba").write_bytes(images[4].tobytes())
    render(512).save(LOGO / "camgrove-512.png", optimize=True)


if __name__ == "__main__":
    main()
