"""Starts the real app on a real screen and checks that it draws a document.

Usage: launch_test.py <app> <screenshot.png>

The document holds a picture in one bright color. Seeing that color proves that
the app started, opened a window, read the file and drew it. A Mac app gets the
document from the system, as if it was opened in Finder.
"""

import subprocess
import sys
import tempfile
import time
from pathlib import Path

from PIL import Image, ImageGrab

SECONDS = 60
ENOUGH = 10_000


def magenta(screen):
    """How many pixels are magenta. Screens may shift the color a little."""
    colors = screen.convert("RGB").getcolors(screen.width * screen.height)
    return sum(n for n, (r, g, b) in colors if r > 190 and g < 110 and b > 190)


def main():
    app, screenshot = Path(sys.argv[1]).resolve(), sys.argv[2]
    before = magenta(ImageGrab.grab())
    if before >= ENOUGH:
        sys.exit("The screen is magenta before the app starts.")
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        Image.new("RGB", (300, 200), (255, 0, 255)).save(Path(folder, "box.png"))
        note = Path(folder, "launch.md")
        note.write_text("# It works\n\n![box](box.png)\n", encoding="utf-8")
        bundle = app.suffix == ".app"
        command = ["open", "-W", "-n", "-a", app, note] if bundle else [app, note]
        process = subprocess.Popen(command)
        try:
            problem = watch(process, screenshot)
        finally:
            if bundle:
                subprocess.run(["pkill", "-x", "plainleaf"], check=False)
            process.kill()
            process.wait()
    if problem:
        sys.exit(problem)
    print("The app opened a window and drew the document.")


def watch(process, screenshot):
    """Waits for the picture. Returns what went wrong, if anything did."""
    start = time.monotonic()
    while time.monotonic() < start + SECONDS:
        time.sleep(1)
        if process.poll() is not None:
            return f"The app quit with code {process.returncode}."
        screen = ImageGrab.grab()
        screen.save(screenshot)
        if magenta(screen) >= ENOUGH:
            print(f"The document appeared after {time.monotonic() - start:.0f} seconds.")
            time.sleep(2)
            return None if process.poll() is None else "The app quit after drawing."
    explain()
    return f"The document didn't appear within {SECONDS} seconds."


def explain():
    """Shows where a stuck app waits. Only macOS has a tool for that built in."""
    if sys.platform == "darwin":
        for command in (["top", "-l", "2", "-n", "15", "-o", "cpu"],
                        ["sample", "plainleaf", "2", "-mayDie"]):
            try:
                subprocess.run(command, check=False, timeout=60)
            except subprocess.TimeoutExpired:
                print(f"{command[0]} took too long.")


main()
