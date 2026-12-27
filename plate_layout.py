""" Printer-independent multi-plate layout transformations."""

import xml.etree.ElementTree as ET

from bambu2ad5x import plate_origin, bambu_bbox
import math


def local_name(tag):
    return tag.rsplit("}", 1)[-1]


def metadata(element):
    return {
        node.get("key"): node.get("value")
        for node in element
        if local_name(node.tag) == "metadata"
    }


def parse_plate_layout(data):
    """Return ordered plate IDs and their object assignments."""

    root = ET.fromstring(data)

    plates = {}

    for node in root.iter():
        if local_name(node.tag) != "plate":
            continue

        info = metadata(node)
        plate_id = int(info.get("plater_id", len(plates) + 1))

        if plate_id < 1 or plate_id in plates:
            raise ValueError("Invalid or duplicate plate ID")

        objects = []

        for instance in node:
            if local_name(instance.tag) != "model_instance":
                continue

            details = metadata(instance)
            object_id = details.get("object_id")

            if object_id is None:
                raise ValueError("Missing plate object ID")

            objects.append(object_id)

        plates[plate_id] = objects

    if not plates:
        raise ValueError("No plates found")

    if sorted(plates) != list(range(1, len(plates) + 1)):
        raise ValueError("Non-consecutive plate IDs")

    return dict(sorted(plates.items()))


def plate_center(plate_id, count, bed):
    """Return a plate's center in the virtual workspace."""

    ox, oy = plate_origin(
        plate_id - 1,
        count,
        bed.width,
        bed.depth,
    )

    cx, cy = bed.center

    return ox + cx, oy + cy


def object_translations(plates, source, target):
    """Calculate XY translations for each uniquely assigned object."""

    result = {}
    count = len(plates)

    for plate_id, objects in plates.items():
        sx, sy = plate_center(plate_id, count, source)
        tx, ty = plate_center(plate_id, count, target)

        for object_id in objects:
            if object_id in result:
                raise ValueError(
                    f"Repeated object instance: {object_id}"
                )

            result[object_id] = (tx - sx, ty - sy)

    return result


def centered_object_translations(archive, plates, source, target):
    """Center each plate's mesh bounds; retain validated off-plate positions."""
    shifts = object_translations(plates, source, target)
    warnings = []
    for plate_id, objects in plates.items():
        if not objects:
            continue
        bbox = bambu_bbox(archive, set(objects))
        if bbox is None or len(bbox) != 4 or not all(math.isfinite(v) for v in bbox):
            warnings.append(f"Plate {plate_id}: mesh bounds unavailable; retained relative positioning.")
            continue
        x0, y0, x1, y1 = bbox
        tx, ty = plate_center(plate_id, len(plates), target)
        dx, dy = tx - (x0 + x1) / 2, ty - (y0 + y1) / 2
        for object_id in objects:
            shifts[object_id] = (dx, dy)
        if x1 - x0 > target.width or y1 - y0 > target.depth:
            warnings.append(f"Plate {plate_id}: combined models exceed target bed dimensions; rearrange before slicing.")
    # Bambu projects can contain spare objects parked outside all plates.
    # They must not affect centering or accidentally land on a target plate.
    root = ET.fromstring(archive.read("3D/3dmodel.model"))
    build = next((n for n in root if local_name(n.tag) == "build"), None)
    if build is None:
        raise ValueError("Missing model build section")
    parked = set()
    for item in build:
        if local_name(item.tag) != "item":
            continue
        oid = item.get("objectid")
        if oid is None:
            raise ValueError("Missing object plate assignment")
        if oid not in shifts:
            transform = item.get("transform", "1 0 0 0 1 0 0 0 1 0 0 0")
            values = [float(v) for v in transform.split()]
            if len(values) != 12 or not all(math.isfinite(v) for v in values):
                raise ValueError("Invalid build transformation")
            parked.add(oid)
    for oid in sorted(parked):
        try:
            bbox = bambu_bbox(archive, {oid})
        except RecursionError as e:
            raise ValueError(f"Cannot validate off-plate object {oid}: cyclic or excessively deep model components") from e
        if bbox is None or len(bbox) != 4 or not all(math.isfinite(v) for v in bbox):
            raise ValueError(f"Cannot validate off-plate object {oid}: mesh bounds unavailable")
        for plate_id in plates:
            for label, bed in (("source", source), ("target", target)):
                cx, cy = plate_center(plate_id, len(plates), bed)
                if (bbox[0] <= cx + bed.width / 2 and bbox[2] >= cx - bed.width / 2
                        and bbox[1] <= cy + bed.depth / 2 and bbox[3] >= cy - bed.depth / 2):
                    verb = "overlaps" if label == "source" else "would overlap"
                    raise ValueError(f"Unassigned object {oid} {verb} {label} plate {plate_id}; fix its plate assignment in the slicer")
        shifts[oid] = (0, 0)
    if parked:
        warnings.append(f"Preserved positions of {len(parked)} off-plate object(s); excluded from plate centering.")
    return shifts, warnings
