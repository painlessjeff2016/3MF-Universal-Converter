""" Printer-independent multi-plate layout transformations."""

import xml.etree.ElementTree as ET

from bambu2ad5x import plate_origin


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
