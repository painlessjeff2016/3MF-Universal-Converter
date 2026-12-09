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
