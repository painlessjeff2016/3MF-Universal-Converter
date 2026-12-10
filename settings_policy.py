"""Conservative printer-independent process settings policy."""

from copy import deepcopy
from enum_compatibility import normalize_enum

from bambu2ad5x import (
    PRINT_OPTS,
    FILAMENT_OPTS,
    PRINTER_OPTS,
)

# These settings must never be inherited from downloaded projects.
TRUSTED_ONLY = {
    "plugins",
    "slicing_pipeline_plugin",
    "post_process",
    "print_plugin_config_overrides",
    "filament_plugin_config_overrides",
    "printer_plugin_config_overrides",
    "process_change_extrusion_role_gcode",
    "compatible_printers",
    "compatible_printers_condition",
    "compatible_prints",
    "compatible_prints_condition",
    "inherits",
    "inherits_group",
    "filename_format",
    "notes",
    "enable_arc_fitting",
    "gcode_label_objects",
    "exclude_object",
}

# Deferred until filament capability handling is implemented.
MULTIMATERIAL = {
    "wall_filament",
    "sparse_infill_filament",
    "solid_infill_filament",
    "inner_wall_filament_id",
    "outer_wall_filament_id",
    "internal_solid_filament_id",
    "sparse_infill_filament_id",
    "top_surface_filament_id",
    "bottom_surface_filament_id",
    "support_filament",
    "support_interface_filament",
    "enable_prime_tower",
    "ooze_prevention",
    "flush_into_infill",
    "flush_into_objects",
    "flush_into_support",
    "enable_mixed_color_sublayer",
    "single_extruder_multi_material_priming",
    "toolchange_ordering",
    "toolchange_cyclic_order",
    "toolchange_cyclic_first_layer",
    "wiping_volumes_extruders",
}

PROTECTED_AUTHOR = {
    "layer_height",
    "initial_layer_print_height",
    "sparse_infill_density",
    "sparse_infill_pattern",
    "wall_loops",
    "wall_generator",
    "bottom_shell_layers",
    "top_shell_layers",
    "enable_support",
    "support_on_build_plate_only",
    "support_threshold_angle",
}


def classify(key):
    if (
        key in TRUSTED_ONLY
        or "gcode" in key
        or "plugin" in key
        or key.startswith("printhost_")
    ):
        return "trusted"

    if key in PRINTER_OPTS or key in {
        "print_extruder_id",
        "print_extruder_variant",
    }:
        return "machine"

    if key in MULTIMATERIAL or key.startswith(
        ("prime_tower_", "wipe_tower_", "toolchange_")
    ):
        return "multimaterial"

    if key in FILAMENT_OPTS:
        return "filament"

    if key == "travel_speed_z":
        return "motion"

    if key.endswith(
        ("_speed", "_acceleration", "_jerk",
         "_junction_deviation")
    ) or key.startswith("accel_to_decel"):
        return "motion"

    if key in PRINT_OPTS:
        return "process"

    return "unknown"


def adapt_shape(value, target):
    """Adapt scalar/list representation without losing values."""

    if isinstance(target, list):
        if not isinstance(value, list):
            if len(target) != 1:
                raise ValueError("Ambiguous target vector")
            return [deepcopy(value)]

        if len(value) != len(target):
            if len(target) == 1 and value and all(
                v == value[0] for v in value
            ):
                return [deepcopy(value[0])]

            raise ValueError("Incompatible vector length")

        return deepcopy(value)

    if isinstance(value, list):
        if len(value) != 1:
            raise ValueError("Cannot collapse multiple values")

        value = value[0]

    if type(value) is not type(target):
        raise ValueError("Incompatible scalar types")

    return deepcopy(value)


def merge_settings(source, target):
    """Produce an experimental settings merge and audit report.

    Does not modify either input dictionary.
    Does not produce a ready-to-print project.
    """

    result = deepcopy(target)

    report = {
        "preserved": [],
        "adapted": [],
        "target_retained": [],
        "unsupported": [],
        "warnings": [],
    }

    for key, value in source.items():
        category = classify(key)

        if category != "process":
            report["target_retained"].append(key)
            continue

        if key not in target:
            report["unsupported"].append(key)

            if key in PROTECTED_AUTHOR:
                report["warnings"].append(
                    f"Protected author setting unsupported: {key}"
                )
            continue

        try:
            adapted = adapt_shape(value, target[key])

            # Known enum differences observed in reference profiles.
            if key == "fuzzy_skin":
                if value == "none" and target[key] == "disabled_fuzzy":
                    adapted = "disabled_fuzzy"
                elif value == "disabled_fuzzy" and target[key] == "none":
                    adapted = "none"

            adapted = normalize_enum(key, adapted)

            result[key] = adapted

            if adapted == value:
                report["preserved"].append(key)
            else:
                report["adapted"].append(key)

        except ValueError as exc:
            report["warnings"].append(f"{key}: {exc}")
            report["target_retained"].append(key)

    return result, report


# Source filament slot assignments are distinct from hardware tool mappings.
SLOT_ASSIGNMENTS = {
    "wall_filament", "sparse_infill_filament", "solid_infill_filament",
    "inner_wall_filament_id", "outer_wall_filament_id",
    "internal_solid_filament_id", "sparse_infill_filament_id",
    "top_surface_filament_id", "bottom_surface_filament_id",
    "support_filament", "support_interface_filament",
}


def palette_mapping(source, target):
    """Match exact material and colour first, otherwise first same-material slot."""
    colours = source.get("filament_colour", [])
    refs = target.get("filament_colour", [])
    types = source.get("filament_type", [])
    ref_types = target.get("filament_type", [])
    if not colours or not refs or len(types) != len(colours) or len(ref_types) != len(refs):
        raise ValueError("Invalid source or reference filament palette")
    mapping = []
    for colour, material in zip(colours, types):
        candidates = [i for i, t in enumerate(ref_types) if t == material]
        if not candidates:
            raise ValueError(f"No reference calibration for material {material}")
        mapping.append(next((i for i in candidates if str(refs[i]).lower() == str(colour).lower()), candidates[0]))
    return mapping


def expand_palette(settings, source, target, report, mapping=None):
    """Map trusted reference calibration to every source colour slot."""
    from bambu2ad5x import PER_FILAMENT_EXTRA, BED_RE

    result = deepcopy(settings)
    colours = source["filament_colour"]
    count = len(colours)
    ref_count = len(target["filament_colour"])
    mapping = palette_mapping(source, target) if mapping is None else mapping
    # Orca may serialize several calibration variants per filament. The
    # self-index vector identifies which logical filament owns each row.
    indices = target.get("filament_self_index", [])
    variants = target.get("filament_extruder_variant", [])
    rows = []
    if len(indices) > ref_count:
        if len(variants) != len(indices):
            raise ValueError("Inconsistent reference calibration variant metadata")
        owners = [int(i) for i in indices]
        if any(not 1 <= i <= ref_count for i in owners):
            raise ValueError("Invalid reference calibration self-index")
        groups = [[j for j, owner in enumerate(owners) if owner == i+1]
                  for i in range(ref_count)]
        if any(not group for group in groups):
            raise ValueError("Missing reference calibration variant rows")
        rows = [j for i in mapping for j in groups[i]]
        new_indices = [str(slot+1) for slot, i in enumerate(mapping) for _ in groups[i]]
    extra_slot_keys = {
        "filament_nozzle_map", "filament_volume_map", "filament_is_mixed",
        "filament_mixed_components", "filament_mixed_gradient",
        "filament_mixed_gradient_curve", "filament_mixed_gradient_per_part",
        "filament_mixed_gradient_range", "filament_mixed_sublayer_ratios",
    }
    for key, value in target.items():
        if (isinstance(value, list)
                and (key in PER_FILAMENT_EXTRA or key in extra_slot_keys
                     or (key in FILAMENT_OPTS and key not in PRINTER_OPTS)
                     or BED_RE.match(key))):
            if rows and len(value) == len(indices):
                result[key] = [deepcopy(value[j]) for j in rows]
            elif len(value) == ref_count:
                result[key] = [deepcopy(value[i]) for i in mapping]
            elif len(value) == 1:
                result[key] = [deepcopy(value[0]) for _ in colours]
    if ref_count > 1:
        for i, ref in enumerate(mapping):
            if str(colours[i]).lower() != str(target["filament_colour"][ref]).lower():
                report["warnings"].append(f"Filament {i+1}: no exact colour match; using reference calibration {ref+1}.")
    for key in ("filament_colour", "filament_multi_colour", "filament_colour_type"):
        value = source.get(key)
        if isinstance(value, list) and len(value) == count:
            result[key] = deepcopy(value)
        elif key == "filament_colour":
            raise ValueError("Invalid source palette")
        elif key in result and key in source:
            report["warnings"].append(f"{key}: incompatible source vector; review colour metadata")

    result["filament_map"] = ["1"] * count
    result["filament_self_index"] = new_indices if rows else [str(i + 1) for i in range(count)]
    for key in ("flush_volumes_matrix", "flush_volumes_vector"):
        if key in target or key in source:
            size = count * count if key.endswith("matrix") else 2 * count
            # Use the trusted reference's purge defaults, not foreign machine tuning.
            base = target.get(key, [])
            if key.endswith("matrix"):
                result[key] = ["0" if i == j else "140" for i in range(count) for j in range(count)]
            else:
                if isinstance(base, list) and len(base) == 2 * ref_count:
                    result[key] = [deepcopy(base[2*i+j]) for i in mapping for j in (0, 1)]
                else:
                    result[key] = ["0", "0"] * count

    if count > 1:
        report["warnings"].append("Filament purge calibration is not validated; configure purge volumes if using automatic changes.")

    for key in SLOT_ASSIGNMENTS:
        if key not in source or key not in target:
            continue
        try:
            value = adapt_shape(source[key], target[key])
            indices = value if isinstance(value, list) else [value]
            if any(not 0 <= int(v) <= count for v in indices):
                raise ValueError("Filament assignment outside source palette")
            result[key] = value
            if key not in report["preserved"]:
                report["preserved"].append(key)
            if key in report["target_retained"]:
                report["target_retained"].remove(key)
        except (ValueError, TypeError):
            report["warnings"].append(f"{key}: verify source filament assignment")
    return result
