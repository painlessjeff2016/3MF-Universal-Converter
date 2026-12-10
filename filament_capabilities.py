"""Determine target printer filament capabilities."""

from dataclasses import dataclass
from typing import Optional


def enabled(value):
    if isinstance(value, list):
        value = value[0] if value else None

    return str(value).strip().lower() in (
        "1", "true", "yes", "enabled"
    )


@dataclass(frozen=True)
class FilamentCapabilities:
    nozzle_count: int
    automatic_switching: Optional[bool]
    manual_changes: Optional[bool]
    max_slots: Optional[int]

    @property
    def mode(self):
        if self.nozzle_count > 1:
            return "multiple-tools"

        if self.automatic_switching is True:
            return "automatic-switching"

        if self.automatic_switching is None:
            return "switching-unconfirmed"

        if self.manual_changes:
            return "manual-changes"

        return "single-material"


def detect_capabilities(profile, *, max_slots=None,
                        manual_changes=None):

    settings = profile.settings
    nozzle_count = len(profile.nozzle_diameters)

    if nozzle_count < 1:
        raise ValueError("Reference has no nozzle configuration")

    switcher = settings.get("has_filament_switcher")

    if enabled(switcher):
        automatic = True
    elif enabled(settings.get("single_extruder_multi_material")):
        automatic = None
    else:
        automatic = False

    if enabled(settings.get("manual_filament_change")):
        manual_changes = True

    if max_slots is not None and max_slots < 1:
        raise ValueError("Invalid filament slot count")

    if (
        nozzle_count == 1
        and automatic is False
        and manual_changes is not True
        and max_slots is None
    ):
        max_slots = 1

    return FilamentCapabilities(
        nozzle_count=nozzle_count,
        automatic_switching=automatic,
        manual_changes=manual_changes,
        max_slots=max_slots,
    )


def plate_warnings(archive, settings, layout, capabilities):
    """Conservative per-plate diagnostics; never change the project palette."""
    from bambu2ad5x import analyze_filaments

    count = len(settings.get("filament_colour", []))
    if count <= 1:
        return []
    info = analyze_filaments(archive, settings, count)
    warnings = []
    for plate_id, objects in layout.items():
        if not objects:
            continue
        known = (info["used"] is not None
                 and all(o in info["obj_used"] for o in objects))
        used = set().union(*(info["obj_used"][o] for o in objects)) if known else set()
        if not known:
            warnings.append(f"Plate {plate_id}: filament usage uncertain; verify before printing.")
        elif len(used) > 1 and capabilities.automatic_switching is False:
            warnings.append(f"Plate {plate_id}: {len(used)} colours require manual changes or rearrangement; assignments retained.")
        elif len(used) > 1 and capabilities.automatic_switching is None:
            warnings.append(f"Plate {plate_id}: verify automatic filament switching; reference capability is unconfirmed.")
        elif capabilities.max_slots is not None and len(used) > capabilities.max_slots:
            warnings.append(f"Plate {plate_id}: exceeds confirmed filament capacity; review mapping.")
    return warnings
