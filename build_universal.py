#!/usr/bin/env python3
"""Build the universal desktop app on the current platform."""
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent
NAME = "3MF-Universal-Converter"

def main():
    os.chdir(ROOT)
    for path in ("assets/universal-icon.png", "assets/universal-icon.ico"):
        if not Path(path).is_file():
            raise SystemExit(f"Missing required asset: {path}")
    subprocess.run([sys.executable, "-m", "unittest", "discover", "-s", "tests", "-v"], check=True)
    args = [sys.executable, "-m", "PyInstaller", "--noconfirm", "--clean",
            "--onefile", "--name", NAME, "--collect-all", "tkinterdnd2",
            "--hidden-import", "PIL.ImageTk",
            "--add-data", "assets/universal-icon.png:assets",
            "--add-data", "assets/universal-icon.ico:assets"]
    if sys.platform == "win32":
        args += ["--windowed", "--icon", "assets/universal-icon.ico"]
    elif sys.platform != "linux":
        raise SystemExit("Universal packaging currently supports Windows and Linux")
    args.append("universal_gui.py")
    subprocess.run(args, check=True)

if __name__ == "__main__":
    main()
