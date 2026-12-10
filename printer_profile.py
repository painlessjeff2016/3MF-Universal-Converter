#!/usr/bin/env python3
"""Load trusted target printer profiles for universal 3MF conversion."""

import argparse
import json
import math
import zipfile
from dataclasses import dataclass
from pathlib import Path
from typing import Optional

SETTINGS = "Metadata/project_settings.config"


def first(value):
    if isinstance(value, list):
        return value[0] if value else None
    return value


def load_settings(path):
    path = Path(path).expanduser()

    if path.suffix.lower() == ".json":
        data = json.loads(path.read_text(encoding="utf-8-sig"))
    elif path.suffix.lower() == ".3mf":
        with zipfile.ZipFile(path) as archive:
            if archive.namelist().count(SETTINGS) != 1:
                raise ValueError(
                    "Reference must contain exactly one project settings file"
                )
            data = json.loads(
                archive.read(SETTINGS).decode("utf-8-sig")
            )
    else:
        raise ValueError("Reference must be a .3mf or .json file")

    if not isinstance(data, dict):
        raise ValueError("Invalid printer configuration")

    return data


def parse_printable_area(area):
    if not isinstance(area, list):
        raise ValueError("Missing or invalid printable_area")

    points = []

    for item in area:
        if isinstance(item, str):
            x, y = item.lower().split("x")
        elif isinstance(item, (tuple, list)) and len(item) == 2:
            x, y = item
        else:
            raise ValueError(f"Invalid bed coordinate: {item!r}")

        point = (float(x), float(y))

        if not all(math.isfinite(v) for v in point):
            raise ValueError("Non-finite bed coordinate")

        points.append(point)

    if len(set(points)) < 3:
        raise ValueError("Invalid printable area polygon")

    return tuple(points)


@dataclass(frozen=True)
class BedGeometry:
    points: tuple

    @property
    def min_x(self):
        return min(p[0] for p in self.points)

    @property
    def max_x(self):
        return max(p[0] for p in self.points)

    @property
    def min_y(self):
        return min(p[1] for p in self.points)

    @property
    def max_y(self):
        return max(p[1] for p in self.points)

    @property
    def width(self):
        return self.max_x - self.min_x

    @property
    def depth(self):
        return self.max_y - self.min_y

    @property
    def center(self):
        return (
            (self.min_x + self.max_x) / 2,
            (self.min_y + self.max_y) / 2,
        )

    @property
    def origin(self):
        x, y = self.center

        if abs(x) < 0.01 and abs(y) < 0.01:
            return "centered"

        if abs(self.min_x) < 0.01 and abs(self.min_y) < 0.01:
            return "front-left"

        return "custom"


@dataclass
class PrinterProfile:
    source: Path
    settings: dict
    bed: BedGeometry

    @classmethod
    def load(cls, path):
        path = Path(path).expanduser().resolve()
        settings = load_settings(path)

        if not first(settings.get("printer_model")):
            raise ValueError("Reference has no printer_model")

        bed = BedGeometry(
            parse_printable_area(settings.get("printable_area"))
        )

        if bed.width <= 0 or bed.depth <= 0:
            raise ValueError("Invalid bed dimensions")

        return cls(path, settings, bed)

    @property
    def model(self):
        return str(first(self.settings["printer_model"]))

    @property
    def name(self):
        return first(self.settings.get("printer_settings_id")) or self.model

    @property
    def height(self):
        value = first(self.settings.get("printable_height"))
        return float(value) if value is not None else None

    @property
    def nozzle_diameters(self):
        values = self.settings.get("nozzle_diameter", [])
        if not isinstance(values, list):
            values = [values]

        return tuple(float(v) for v in values)

    @property
    def gcode_flavor(self):
        return first(self.settings.get("gcode_flavor"))

    def report(self):
        return {
            "printer_model": self.model,
            "printer_settings_id": self.name,
            "bed": {
                "width": self.bed.width,
                "depth": self.bed.depth,
                "height": self.height,
                "origin": self.bed.origin,
                "center": self.bed.center,
                "polygon": self.bed.points,
            },
            "nozzle_diameters": self.nozzle_diameters,
            "gcode_flavor": self.gcode_flavor,
            "extruder_type": self.settings.get("extruder_type"),
            "extruder_max_nozzle_count": self.settings.get(
                "extruder_max_nozzle_count"
            ),
            "single_extruder_multi_material": self.settings.get(
                "single_extruder_multi_material"
            ),
            "default_print_profile": self.settings.get(
                "default_print_profile"
            ),
            "default_filament_profile": self.settings.get(
                "default_filament_profile"
            ),
            "machine_start_gcode": self.settings.get(
                "machine_start_gcode"
            ),
            "machine_end_gcode": self.settings.get(
                "machine_end_gcode"
            ),
            "machine_pause_gcode": self.settings.get(
                "machine_pause_gcode"
            ),
            "change_filament_gcode": self.settings.get(
                "change_filament_gcode"
            ),
        }


def main():
    parser = argparse.ArgumentParser(
        description="Inspect a trusted 3MF printer reference"
    )
    parser.add_argument("reference")
    args = parser.parse_args()

    profile = PrinterProfile.load(args.reference)
    print(json.dumps(profile.report(), indent=4, ensure_ascii=False))


if __name__ == "__main__":
    main()
