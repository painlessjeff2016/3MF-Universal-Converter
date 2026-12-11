#!/usr/bin/env python3
"""GNOME UI for the native converter; no conversion logic is implemented here."""
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import zipfile

TITLE = "3MF Universal Converter"
CONFIG = Path(os.environ.get("XDG_CONFIG_HOME", str(Path.home() / ".config"))) / "3mf-universal-converter" / "nautilus"
CACHE = Path(os.environ.get("XDG_CACHE_HOME", str(Path.home() / ".cache"))) / "3mf-universal-converter"
CLI = "/usr/bin/3mf-convert"

def dialog(*args):
    return subprocess.run(["zenity", "--title", TITLE, *args], capture_output=True, text=True)

def configure():
    result = dialog("--file-selection", "--file-filter=3MF projects | *.3mf *.3MF")
    if result.returncode:
        return None
    ref = Path(result.stdout.rstrip("\n"))
    if not ref.is_file():
        raise ValueError("Invalid reference file")
    suffix(ref)
    CONFIG.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(mode="w", dir=CONFIG, delete=False) as temp:
        temp.write(str(ref))
        name = temp.name
    os.replace(name, CONFIG / "reference")
    return ref

def suffix(ref):
    value = subprocess.check_output([CLI, "--reference", str(ref), "--printer-suffix"], text=True).strip()
    if not re.fullmatch(r"[A-Za-z0-9_]{1,64}", value):
        raise ValueError("Invalid printer suffix")
    return value

def reference():
    path = CONFIG / "reference"
    if path.is_file():
        ref = Path(path.read_text())
        if ref.is_file():
            return ref
    return configure()

def preferences():
    flag = CONFIG / "trash-original"
    result = dialog("--list", "--radiolist", "--column=Select", "--column=After successful conversion",
                    "FALSE" if flag.exists() else "TRUE", "Keep original",
                    "TRUE" if flag.exists() else "FALSE", "Move original to Trash")
    if result.returncode == 0:
        CONFIG.mkdir(parents=True, exist_ok=True)
        if result.stdout.strip() == "Move original to Trash":
            flag.touch()
        else:
            flag.unlink(missing_ok=True)

def material_preferences():
    flag = CONFIG / "strict-materials"
    result = dialog("--list", "--radiolist", "--column=Select", "--column=Material handling",
                    "FALSE" if flag.exists() else "TRUE", "Automatic fallback",
                    "TRUE" if flag.exists() else "FALSE", "Strict matching")
    if result.returncode == 0:
        CONFIG.mkdir(parents=True, exist_ok=True)
        if result.stdout.strip() == "Strict matching":
            flag.touch()
        else:
            flag.unlink(missing_ok=True)

def validate(path):
    with zipfile.ZipFile(path) as archive:
        if archive.testzip() is not None:
            raise ValueError("Corrupt converted archive")
        if "Metadata/project_settings.config" not in archive.namelist():
            raise ValueError("Missing project settings")

def convert(src, ref, model):
    if src.is_symlink() or not src.is_file() or src.suffix.lower() != ".3mf":
        return "Skipped: " + src.name
    if src.samefile(ref) or src.stem.lower().endswith(("_universal", "_" + model.lower())):
        return "Skipped: " + src.name
    output = src.with_name(src.stem + "_" + model + ".3mf")
    if os.path.lexists(output):
        return "Output already exists: " + output.name
    CACHE.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".3mf-convert.", dir=src.parent) as folder, tempfile.NamedTemporaryFile(mode="w", prefix="conversion-", suffix=".log", dir=CACHE, delete=False) as log:
        temp = Path(folder) / "converted.3mf"
        progress = subprocess.Popen(["zenity", "--progress", "--title", TITLE, "--text", "Converting " + src.name,
                                     "--percentage=0", "--auto-close", "--no-cancel"], stdin=subprocess.PIPE, text=True)
        def update(percent, message):
            try:
                progress.stdin.write(str(percent) + "\n# " + message.replace("\n", " ") + "\n")
                progress.stdin.flush()
            except (BrokenPipeError, OSError):
                pass
        try:
            material_args = ["--strict-materials"] if (CONFIG / "strict-materials").is_file() else []
            substitutions = []
            with subprocess.Popen([CLI, str(src), "--reference", str(ref), "--output", str(temp), "--progress", *material_args],
                                  stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace") as worker:
                for line in worker.stdout:
                    log.write(line)
                    if line.startswith("WARNING: ") and "material substitution:" in line:
                        substitutions.append(line.strip())
                    match = re.match(r"3MF_PROGRESS\|(\d+)\|(.*)", line)
                    if match:
                        update(min(90, int(match[1]) * 90 // 100), match[2])
                if worker.wait():
                    raise ValueError("Conversion failed")
            update(95, "Validating converted archive")
            validate(temp)
            os.link(temp, output)  # atomic, never overwrites
            message = "Original preserved."
            if (CONFIG / "trash-original").is_file():
                result = subprocess.run(["gio", "trash", "--", str(src)], capture_output=True, text=True)
                message = "Original moved to Trash." if result.returncode == 0 else "Could not trash original; preserved."
            update(100, "Conversion complete")
            return "\n".join([output.name + ": " + message, *substitutions])
        except Exception as exc:
            log.write(str(exc) + "\n")
            raise ValueError(str(exc) + ". See log: " + log.name) from exc
        finally:
            try:
                progress.stdin.close()
            except OSError:
                pass
            progress.terminate()
            progress.wait()

def main(args):
    try:
        if args == ["--configure"]:
            configure()
            return 0
        if args == ["--preferences"]:
            preferences()
            material_preferences()
            return 0
        ref = reference()
        if ref is None:
            return 0
        model = suffix(ref)
        messages = []
        failed = False
        for name in args:
            try:
                messages.append(convert(Path(name), ref, model))
            except Exception as exc:
                failed = True
                messages.append(Path(name).name + ": " + str(exc))
        dialog("--error" if failed else "--info", "--text", "\n".join(messages))
        return int(failed)
    except Exception as exc:
        dialog("--error", "--text", str(exc))
        return 1

if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
