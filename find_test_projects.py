#!/usr/bin/env python3
"""Find suitable projects for initial universal conversion tests."""

import sys
import zipfile
from pathlib import Path

from printer_profile import PrinterProfile
from universal_converter import validate_source

directory = Path(
    sys.argv[1] if len(sys.argv) > 1 else "~/Downloads"
).expanduser()

reference = PrinterProfile.load(
    sys.argv[2] if len(sys.argv) > 2
    else "~/Downloads/phone-holder.3mf"
)

found = 0

for path in sorted(directory.glob("*.3mf")):
    try:
        profile = PrinterProfile.load(path)

        if profile.model == reference.model:
            continue

        if profile.nozzle_diameters != reference.nozzle_diameters:
            continue

        if profile.settings.get("filament_type") != \
                reference.settings.get("filament_type"):
            continue

        with zipfile.ZipFile(path) as archive:
            validate_source(archive, profile)

        print(f"\nCOMPATIBLE CANDIDATE: {path.name}")
        print(f"  Printer: {profile.model}")
        print(f"  Bed: {profile.bed.width} x {profile.bed.depth}")
        print(f"  Origin: {profile.bed.origin}")
        print(f"  Layer height: {profile.settings.get('layer_height')}")
        print(f"  Filament: {profile.settings.get('filament_type')}")

        found += 1

    except Exception:
        continue

print(f"\nFound {found} candidate(s).")
