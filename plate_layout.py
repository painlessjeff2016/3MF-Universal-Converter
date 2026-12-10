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
    """Center each plate's combined world-space mesh bounds, without rearranging."""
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
    return shifts, warnings
