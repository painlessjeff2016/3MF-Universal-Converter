"""Validate declarative Orca/Bambu layer colour transitions.

Do not import arbitrary executable layer G-code from downloaded projects.
"""
import math
import re
import xml.etree.ElementTree as ET
from dataclasses import dataclass
from xml.parsers import expat

LAYER_FILE = "Metadata/custom_gcode_per_layer.xml"
COMMANDS = {"tool_change", "color_change", "colour_change"}


@dataclass(frozen=True)
class PreparedLayerChanges:
    data: bytes
    events: list
    removed_plates: tuple = ()
    removed_events: int = 0

    def warning(self):
        if self.removed_plates:
            ids = ", ".join(str(pid) for pid in self.removed_plates)
            return (f"Removed layer metadata for absent trailing plates {ids} "
                    f"({self.removed_events} colour transitions); preserved "
                    f"{len(self.events)} transitions on existing plates.")
        return None


def prepare_layer_changes(data, count, plate_ids):
    """Validate all commands, then trim a complete trailing split-export suffix.

    The strict validator remains available below. Cleanup requires complete,
    consecutive metadata covering every actual plate, and some retained colour
    changes. No plate IDs or surviving transitions are reassigned.
    """
    root = ET.fromstring(data)
    records = []
    for plate in root:
        info = next((n for n in plate if n.tag.rsplit("}", 1)[-1] == "plate_info"), None)
        records.append(int(info.get("id", "0")) if info is not None else 0)
    all_ids = set(records)
    # Validate even records that will be removed; do not hide unsafe commands.
    all_events = validate_layer_changes(data, count, all_ids)
    events = [event for event in all_events if event[0] in plate_ids]
    removed_events = len(all_events) - len(events)
    if not removed_events:
        return PreparedLayerChanges(data, validate_layer_changes(data, count, plate_ids))
    known = set(plate_ids)
    if (not events or not known.issubset(all_ids)
            or sorted(known) != list(range(1, len(known) + 1))
            or sorted(all_ids) != list(range(1, len(all_ids) + 1))):
        raise ValueError("Layer colour transition references a missing plate")

    # Expat supplies byte offsets, so surviving XML, including comments and
    # precise decimal heights, is retained without reserialization or regex edits.
    data.decode("utf-8")
    parser = expat.ParserCreate(namespace_separator="}")
    depth = 0
    start = None
    spans = []

    def opened(name, attributes):
        nonlocal depth, start
        if depth == 1:
            start = parser.CurrentByteIndex
        depth += 1

    def closed(name):
        nonlocal depth
        depth -= 1
        if depth == 1:
            end = data.index(b">", parser.CurrentByteIndex) + 1
            spans.append((start, end))

    def reject_doctype(*args):
        raise ValueError("DTD declarations are unsupported")

    parser.StartElementHandler = opened
    parser.EndElementHandler = closed
    parser.StartDoctypeDeclHandler = reject_doctype
    parser.Parse(data, True)
    if len(spans) != len(records):
        raise ValueError("Unexpected layer metadata structure")
    parts = []
    cursor = 0
    for pid, (start, end) in zip(records, spans):
        if pid not in known:
            parts.append(data[cursor:start])
            cursor = end
    parts.append(data[cursor:])
    prepared = b"".join(parts)
    retained = validate_layer_changes(prepared, count, plate_ids)
    return PreparedLayerChanges(prepared, retained, tuple(sorted(all_ids - known)), removed_events)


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
