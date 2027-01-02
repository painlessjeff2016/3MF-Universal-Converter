#!/usr/bin/env python3
"""Experimental universal 3MF converter.

Experimental scope: multi-plate Orca/Bambu projects with preserved palettes.
Always review and reslice the output before printing.
"""

import argparse
import json
import math
import os
import re
import sys
import tempfile
import zipfile
import xml.etree.ElementTree as ET

from pathlib import Path

from printer_profile import PrinterProfile
from geometry import translate_point
from plate_layout import parse_plate_layout, object_translations, centered_object_translations
from monochrome import (
    remove_color_painting,
    remap_model_settings,
    monochrome_settings,
)
from settings_policy import merge_settings, expand_palette, palette_mapping
from preset_inheritance import rebuild_inheritance
from filament_capabilities import detect_capabilities, plate_warnings
from layer_changes import LAYER_FILE, validate_layer_changes, prepare_layer_changes

SETTINGS = "Metadata/project_settings.config"
MODEL = "3D/3dmodel.model"
MODEL_SETTINGS = "Metadata/model_settings.config"


def local_name(tag):
    return tag.rsplit("}", 1)[-1]


def emit_progress(enabled, percent, message):
    if callable(enabled):
        enabled(int(percent), message)
    elif enabled:
        print(
            f"3MF_PROGRESS|{int(percent)}|{message}",
            file=sys.stderr,
            flush=True,
        )


def translate_model(data, source, target, shifts=None):
    root = ET.fromstring(data)

    if root.get("unit", "millimeter") != "millimeter":
        raise ValueError(
            "Only millimeter-based models are supported"
        )

    build = next(
        (node for node in root
         if local_name(node.tag) == "build"),
        None,
    )

    if build is None:
        raise ValueError("Missing model build section")

    items = [
        node for node in build
        if local_name(node.tag) == "item"
    ]

    if not items:
        raise ValueError("No build items found")

    # Preserve namespace declarations and component
    # references by editing only the build item tags.
    text = data.decode("utf-8")

    pattern = re.compile(
        r"<(?:[\w.-]+:)?item\b[^>]*>"
    )

    count = 0

    def update_item(match):
        nonlocal count

        tag = match.group(0)

        transform = re.search(
            r'\btransform\s*=\s*"([^"]*)"',
            tag,
        )

        if transform:
            values = [
                float(v)
                for v in transform.group(1).split()
            ]
        else:
            values = [
                1, 0, 0,
                0, 1, 0,
                0, 0, 1,
                0, 0, 0,
            ]

        if len(values) != 12 or not all(
            math.isfinite(v) for v in values
        ):
            raise ValueError("Invalid build transformation")

        if shifts is not None:
            obj = re.search(r'\bobjectid="([^"]+)"', tag)

            if obj is None or obj.group(1) not in shifts:
                raise ValueError("Missing object plate assignment")

            dx, dy = shifts[obj.group(1)]
            if dx == 0 and dy == 0:
                # Preserve exact transform bytes for validated parked objects.
                count += 1
                return tag
            values[9] += dx
            values[10] += dy
        else:
            values[9], values[10] = translate_point(
                values[9],
                values[10],
                source.bed,
                target.bed,
            )

        formatted = " ".join(
            f"{v:.12g}" for v in values
        )

        attribute = f'transform="{formatted}"'

        count += 1

        if transform:
            return (
                tag[:transform.start()]
                + attribute
                + tag[transform.end():]
            )

        ending = "/>" if tag.endswith("/>") else ">"

        return (
            tag[:-len(ending)].rstrip()
            + " " + attribute + ending
        )

    converted = pattern.sub(update_item, text)

    if count != len(items):
        raise ValueError(
            "Unexpected build item structure"
        )

    ET.fromstring(converted)

    return converted.encode("utf-8")


def is_cache(name):
    return (
        bool(re.fullmatch(
            r"Metadata/plate_\d+\.(json|gcode)(\.md5)?",
            name,
            flags=re.I,
        ))
        or name in {
            "Metadata/slice_info.config",
            "Metadata/filament_sequence.json",
        }
    )


def validate_source(archive, source, force_monochrome=False):
    names = archive.namelist()

    if len(names) != len(set(names)):
        raise ValueError("Duplicate archive members")

    for name in names:
        path = Path(name)

        if (
            path.is_absolute()
            or ".." in path.parts
            or "\\" in name
        ):
            raise ValueError(
                f"Unsafe archive member: {name}"
            )

    if MODEL not in names:
        raise ValueError("Missing main model")

    if MODEL_SETTINGS not in names:
        raise ValueError("Missing model settings")

    colours = source.settings.get("filament_colour")

    if not isinstance(colours, list) or not colours:
        raise ValueError("Missing source filament colours")

    config = ET.fromstring(
        archive.read(MODEL_SETTINGS)
    )

    plates = [
        node for node in config.iter()
        if local_name(node.tag) == "plate"
    ]

    if not plates:
        raise ValueError("No plates found")

    layout = parse_plate_layout(
        archive.read(MODEL_SETTINGS)
    )

    if LAYER_FILE in names:
        if force_monochrome:
            raise ValueError("Explicit monochrome conversion of layer-change projects is not supported")
        prepare_layer_changes(archive.read(LAYER_FILE), len(colours), layout)

    # Reject ambiguous repeated object instances.
    object_translations(
        layout, source.bed, source.bed
    )

    # Validate explicit filament slot assignments.
    for node in config.iter():
        if (
            local_name(node.tag) == "metadata"
            and node.get("key") == "extruder"
            and node.get("value") is not None
            and not force_monochrome
        ):
            if not 0 <= int(node.get("value")) <= len(colours):
                raise ValueError("Filament assignment outside source palette")



def convert(source_path, reference_path, output_path,
            progress=False, force_monochrome=False):

    source_path = Path(source_path).expanduser().resolve()
    output_path = Path(output_path).expanduser().resolve()

    if output_path.exists():
        raise FileExistsError(
            f"Output already exists: {output_path}"
        )

    emit_progress(progress, 2, "Loading printer profiles")

    source = PrinterProfile.load(source_path)
    target = PrinterProfile.load(reference_path)

    if output_path == target.source:
        raise ValueError("Cannot overwrite reference")

    capabilities = detect_capabilities(target)

    if capabilities.nozzle_count != 1:
        raise ValueError(
            "Only single-nozzle targets are supported"
        )

    if not target.settings.get("filament_colour"):
        raise ValueError("Target reference has no filaments")
    if force_monochrome and len(target.settings["filament_colour"]) != 1:
        raise ValueError("Explicit monochrome conversion requires a one-filament reference")

    if (
        not source.nozzle_diameters
        or len(target.nozzle_diameters) != 1
        or any(
            not math.isclose(
                diameter,
                target.nozzle_diameters[0],
                rel_tol=0,
                abs_tol=0.000001,
            )
            for diameter in source.nozzle_diameters
        )
    ):
        raise ValueError(
            f"Incompatible nozzle diameters: "
            f"source={source.nozzle_diameters}, "
            f"target={target.nozzle_diameters}"
        )

    mapping = palette_mapping(source.settings, target.settings)

    emit_progress(progress, 10, "Validating source project")
    prepared_layers = None

    with zipfile.ZipFile(source_path) as archive:
        validate_source(
            archive, source,
            force_monochrome=force_monochrome,
        )

        layout = parse_plate_layout(
            archive.read(MODEL_SETTINGS)
        )

        shifts, warnings = centered_object_translations(
            archive, layout, source.bed, target.bed
        )
        if not force_monochrome:
            warnings.extend(plate_warnings(archive, source.settings, layout, capabilities))
        if LAYER_FILE in archive.namelist():
            prepared_layers = prepare_layer_changes(
                archive.read(LAYER_FILE), len(source.settings["filament_colour"]), layout
            )
            events = prepared_layers.events
            if prepared_layers.warning():
                warnings.append(prepared_layers.warning())
            if events:
                warnings.append(f"Preserved {len(events)} layer colour transitions. Verify layer heights and target filament-change behavior in OrcaSlicer.")
                if capabilities.automatic_switching is False:
                    warnings.append("Manual filament changes required; verify target-compatible pauses before printing.")
                elif capabilities.automatic_switching is None:
                    warnings.append("Automatic switching is unconfirmed; verify target tool changes before printing.")


    emit_progress(progress, 20, "Merging process settings")

    settings, report = merge_settings(
        source.settings,
        target.settings,
    )
    if prepared_layers is not None and prepared_layers.removed_plates:
        report["adapted"].append(LAYER_FILE)

    report["warnings"].extend(warnings)
    if not force_monochrome:
        settings = expand_palette(settings, source.settings, target.settings, report, mapping)

    if force_monochrome:
        settings = monochrome_settings(
            settings, target.settings
        )

        report["warnings"].append(
            "Explicit monochrome conversion: "
            "original filament assignments discarded."
        )

    if force_monochrome or capabilities.automatic_switching is False:
        settings["enable_prime_tower"] = "0"
        if "enable_prime_tower" not in report["adapted"]:
            report["adapted"].append("enable_prime_tower")
    settings = rebuild_inheritance(settings, target.settings, report, [0] if force_monochrome else mapping)

    # Do not publish connection credentials embedded
    # in a trusted reference project.
    for key in (
        "print_host",
        "print_host_webui",
        "printhost_apikey",
        "printhost_password",
        "printhost_user",
        "printhost_cafile",
    ):
        if key in settings:
            settings[key] = ""

    # Executable integration settings originate exclusively from the trusted reference.
    # Never import scripts or plugins from downloaded source projects.
    if any(target.settings.get(key) for key in ("post_process", "plugins", "slicing_pipeline_plugin")):
        report["warnings"].append("Trusted reference integrations retained; verify local scripts and plugins before slicing.")
    if capabilities.automatic_switching is None:
        report["warnings"].append("Reference switching flags are ambiguous; target prime tower and switching configuration retained.")

    emit_progress(progress, 35, "Translating geometry")

    fd, temporary = tempfile.mkstemp(
        prefix=".universal-",
        suffix=".3mf",
        dir=output_path.parent,
    )

    os.close(fd)

    try:
        with zipfile.ZipFile(source_path) as src:
            model = translate_model(
                src.read(MODEL),
                source,
                target,
                shifts=shifts,
            )

            if force_monochrome:
                model = remove_color_painting(model)

            members = src.infolist()

            total = max(
                1, sum(i.file_size for i in members)
            )

            processed = 0

            with zipfile.ZipFile(
                temporary, "w", zipfile.ZIP_DEFLATED
            ) as dst:

                dst.comment = src.comment

                for info in members:
                    original_size = info.file_size
                    name = info.filename

                    emit_progress(
                        progress,
                        40 + 50 * processed / total,
                        f"Processing {name}",
                    )

                    if not is_cache(name):
                        if name == SETTINGS:
                            data = json.dumps(
                                settings,
                                indent=4,
                                ensure_ascii=False,
                            ).encode("utf-8")
                        elif name == MODEL:
                            data = model
                        elif name == LAYER_FILE:
                            data = prepared_layers.data
                        elif name == MODEL_SETTINGS and force_monochrome:
                            data = remap_model_settings(src.read(info))
                        elif name.endswith(".model") and force_monochrome:
                            data = remove_color_painting(src.read(info))
                        else:
                            data = src.read(info)

                        dst.writestr(info, data)

                    processed += original_size

        emit_progress(
            progress, 92, "Validating output archive"
        )

        with zipfile.ZipFile(temporary) as archive:
            bad = archive.testzip()

            if bad:
                raise ValueError(
                    f"Corrupt archive member: {bad}"
                )

            result = json.loads(archive.read(SETTINGS))

            if result["printer_model"] != target.settings[
                "printer_model"
            ]:
                raise ValueError("Target printer mismatch")

            ET.fromstring(archive.read(MODEL))

        # Atomic publication without overwriting an
        # existing output, even if created concurrently.
        os.link(temporary, output_path)

    finally:
        if os.path.exists(temporary):
            os.unlink(temporary)

    emit_progress(progress, 100, "Conversion complete")

    return report


def main():
    parser = argparse.ArgumentParser(
        description=__doc__
    )

    parser.add_argument("source")
    parser.add_argument("--reference", required=True)
    parser.add_argument("-o", "--output")
    parser.add_argument("--progress", action="store_true")
    parser.add_argument(
        "--force-monochrome",
        action="store_true",
        help="Explicitly discard original filament colours",
    )

    args = parser.parse_args()

    source = Path(args.source).expanduser()

    output = args.output or source.with_name(
        source.stem + "_Universal.3mf"
    )

    try:
        report = convert(
            source,
            args.reference,
            output,
            progress=args.progress,
            force_monochrome=args.force_monochrome,
        )

        print(f"Saved: {output}")

        for key, values in report.items():
            print(f"{key}: {len(values)}")

        for warning in report["warnings"]:
            print(f"WARNING: {warning}")

        print(
            "Experimental output: inspect and reslice "
            "in OrcaSlicer before printing."
        )

    except (
        ValueError,
        OSError,
        KeyError,
        zipfile.BadZipFile,
        ET.ParseError,
    ) as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1

    return 0


if __name__ == "__main__":
    sys.exit(main())
