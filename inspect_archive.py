#!/usr/bin/env python3
"""Inspect 3MF geometry and archive structure."""

import argparse
import json
import zipfile
import xml.etree.ElementTree as ET

from printer_profile import PrinterProfile


def local_name(tag):
    return tag.rsplit("}", 1)[-1]


def inspect_archive(path):
    profile = PrinterProfile.load(path)

    report = {
        "printer": profile.model,
        "bed_center": profile.bed.center,
        "filament_colours": profile.settings.get(
            "filament_colour"
        ),
        "version": profile.settings.get("version"),
        "model_unit": None,
        "build_items": [],
        "plates": [],
        "plate_metadata": {},
        "custom_layer_gcode": False,
        "archive_members": [],
    }

    with zipfile.ZipFile(profile.source) as archive:
        names = archive.namelist()

        report["archive_members"] = [
            {
                "name": info.filename,
                "size": info.file_size,
            }
            for info in archive.infolist()
        ]

        model_path = "3D/3dmodel.model"

        if model_path in names:
            root = ET.fromstring(archive.read(model_path))

            report["model_unit"] = root.get(
                "unit", "millimeter"
            )

            for element in root.iter():
                if local_name(element.tag) != "build":
                    continue

                for item in element:
                    if local_name(item.tag) != "item":
                        continue

                    transform = item.get("transform")
                    translation = None

                    if transform:
                        values = [
                            float(v)
                            for v in transform.split()
                        ]

                        if len(values) == 12:
                            translation = values[9:12]

                    report["build_items"].append({
                        "objectid": item.get("objectid"),
                        "transform": transform,
                        "translation": translation,
                    })

        config = "Metadata/model_settings.config"

        if config in names:
            root = ET.fromstring(archive.read(config))

            for element in root.iter():
                if local_name(element.tag) == "plate":
                    report["plates"].append(
                        ET.tostring(
                            element,
                            encoding="unicode"
                        )
                    )

        for name in names:
            if (
                name.startswith("Metadata/plate_")
                and name.endswith(".json")
            ):
                try:
                    report["plate_metadata"][name] = (
                        json.loads(archive.read(name))
                    )
                except (ValueError, UnicodeError):
                    report["plate_metadata"][name] = (
                        "Unreadable JSON"
                    )

        report["custom_layer_gcode"] = (
            "Metadata/custom_gcode_per_layer.xml"
            in names
        )

    return report


def main():
    parser = argparse.ArgumentParser(
        description=__doc__
    )
    parser.add_argument("project")
    args = parser.parse_args()

    print(json.dumps(
        inspect_archive(args.project),
        indent=4,
        ensure_ascii=False,
    ))


if __name__ == "__main__":
    main()
