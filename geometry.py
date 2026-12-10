"""Printer-independent bed coordinate transformations."""

from printer_profile import BedGeometry


def translate_point(x, y, source: BedGeometry, target: BedGeometry):
    """Preserve position relative to the center of the bed.

    Never scale the model.
    """
    sx, sy = source.center
    tx, ty = target.center

    return x - sx + tx, y - sy + ty


def center_bbox(bbox, target: BedGeometry):
    """Return the translation required to center a bounding box."""
    x0, y0, x1, y1 = bbox

    cx = (x0 + x1) / 2
    cy = (y0 + y1) / 2

    tx, ty = target.center

    return tx - cx, ty - cy


def translate_bbox(bbox, dx, dy):
    x0, y0, x1, y1 = bbox

    return (
        x0 + dx,
        y0 + dy,
        x1 + dx,
        y1 + dy,
    )


def fits_rectangular_bounds(bbox, target: BedGeometry, margin=0):
    """Check rectangular bed bounds, not irregular polygons or exclusions."""
    if margin < 0:
        raise ValueError("Margin cannot be negative")

    x0, y0, x1, y1 = bbox

    return (
        x0 <= x1
        and y0 <= y1
        and x0 >= target.min_x + margin
        and y0 >= target.min_y + margin
        and x1 <= target.max_x - margin
        and y1 <= target.max_y - margin
    )
