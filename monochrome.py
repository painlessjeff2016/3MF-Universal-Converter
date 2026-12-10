"""Explicit single-filament conversion helpers."""

import re
import xml.etree.ElementTree as ET

from copy import deepcopy


COLOR_ATTRIBUTES = {
    "paint_color",
    "mmu_segmentation",
}

FILAMENT_ASSIGNMENTS = {
    "extruder",
    "wall_filament",
    "solid_infill_filament",
    "sparse_infill_filament",
    "inner_wall_filament_id",
    "outer_wall_filament_id",
    "internal_solid_filament_id",
    "sparse_infill_filament_id",
    "top_surface_filament_id",
    "bottom_surface_filament_id",
    "support_filament",
    "support_interface_filament",
}


def remove_color_painting(data):
    """Remove color painting without touching support or seam painting."""

    pattern = rb'''\s+(?:[\w.-]+:)?(?:paint_color|mmu_segmentation)\s*=\s*(?:"[^"]*"|'[^']*')'''

    result = re.sub(pattern, b"", data)

    ET.fromstring(result)

    return result


def remap_model_settings(data):
    """Remap object and part filament assignments."""

    root = ET.fromstring(data)

    for node in root.iter():
        if node.tag.rsplit("}", 1)[-1] != "metadata":
            continue

        key = node.get("key")
        value = node.get("value")

        if key in FILAMENT_ASSIGNMENTS:
            if value is None:
                continue

            try:
                index = int(value)
            except ValueError:
                raise ValueError(
                    f"Invalid filament assignment: {key}={value}"
                )

            node.set(
                "value",
                "0" if index == 0 and key != "extruder"
                else "1"
            )

        elif key == "filament_maps":
            node.set("value", "1")

        elif key == "filament_volume_maps":
            node.set("value", "0")

    return ET.tostring(
        root,
        encoding="utf-8",
        xml_declaration=True,
    )


def monochrome_settings(settings, target):
    """Use the trusted target's single-filament configuration."""

    result = deepcopy(settings)

    for key, value in target.items():
        if key.startswith(("filament_", "flush_")):
            result[key] = deepcopy(value)

    for key in FILAMENT_ASSIGNMENTS:
        if key in result:
            result[key] = deepcopy(target.get(key, "0"))

    for key in (
        "enable_prime_tower",
        "purge_in_prime_tower",
        "flush_into_infill",
        "flush_into_objects",
        "flush_into_support",
        "ooze_prevention",
        "enable_mixed_color_sublayer",
    ):
        if key in result:
            result[key] = "0"

    if "filament_self_index" in result:
        result["filament_self_index"] = ["1"]

    return result
