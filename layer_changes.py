"""Validate declarative Orca/Bambu layer colour transitions.

Do not import arbitrary executable layer G-code from downloaded projects.
"""
import math
import re
import xml.etree.ElementTree as ET

LAYER_FILE = "Metadata/custom_gcode_per_layer.xml"
COMMANDS = {"tool_change", "color_change", "colour_change"}


def validate_layer_changes(data, count, plate_ids):
    """Return (plate, height, slot) events; preserve original XML bytes."""
    root = ET.fromstring(data)
    def name(node):
        return node.tag.rsplit("}", 1)[-1]
    def attributes(node, allowed):
        if set(node.attrib) - set(allowed):
            raise ValueError("Unsupported layer metadata attributes")
        if (node.text or "").strip() or (node.tail or "").strip():
            raise ValueError("Unexpected text in layer metadata")
    if name(root) != "custom_gcodes_per_layer":
        raise ValueError("Unsupported layer metadata root")
    attributes(root, ())
    events = []
    seen = set()
    for plate in root:
        if name(plate) != "plate":
            raise ValueError("Unsupported layer metadata structure")
        attributes(plate, ())
        info = [n for n in plate if name(n) == "plate_info"]
        if len(info) != 1:
            raise ValueError("Expected one plate_info per layer-change plate")
        pid = int(info[0].get("id", "0"))
        if pid < 1 or pid in seen:
            raise ValueError("Invalid or duplicate layer-change plate")
        seen.add(pid)
        previous = -1
        for node in plate:
            tag = name(node)
            if len(node):
                raise ValueError("Nested layer commands are unsupported")
            if tag == "plate_info":
                attributes(node, ("id",))
            elif tag == "mode":
                attributes(node, ("value",))
                if node.get("value") not in {"MultiAsSingle", "SingleExtruder", "MultiExtruder"}:
                    raise ValueError("Unsupported layer-change mode")
            elif tag == "layer":
                # Bambu may retain empty entries for deleted plates. Actual
                # transitions still require a plate in the project layout.
                if pid not in plate_ids:
                    raise ValueError("Layer colour transition references a missing plate")
                attributes(node, ("top_z", "type", "extruder", "color", "gcode", "extra"))
                if node.get("gcode") not in COMMANDS or node.get("type") != "2" or node.get("extra", ""):
                    raise ValueError("Unsupported or executable custom layer G-code")
                z = float(node.get("top_z", "nan"))
                slot = int(node.get("extruder", "0"))
                if not math.isfinite(z) or z <= 0 or z <= previous or not 1 <= slot <= count:
                    raise ValueError("Invalid layer height or filament slot")
                colour = node.get("color", "")
                if colour and not re.fullmatch(r"#[0-9a-fA-F]{6}(?:[0-9a-fA-F]{2})?", colour):
                    raise ValueError("Invalid layer colour")
                previous = z
                events.append((pid, z, slot))
            else:
                raise ValueError("Unsupported custom layer command")
    return events
