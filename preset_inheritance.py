"""Rebuild preset inheritance and author override tracking."""

from copy import deepcopy

from settings_policy import classify


def rebuild_inheritance(settings, target, report):
    """Prepare inheritance for a single-material target.

    Multi-material inheritance will be implemented separately.
    """

    result = deepcopy(settings)

    preserved = set(report.get("preserved", []))
    preserved.update(report.get("adapted", []))

    original = target.get("different_settings_to_system", [])

    if not isinstance(original, list) or len(original) != 3:
        raise ValueError(
            "Expected single-material target override structure"
        )

    if not all(isinstance(v, str) for v in original):
        raise ValueError("Invalid target override structure")

    process_overrides = set(original[0].split(";")) - {""}
    filament_overrides = set(original[1].split(";")) - {""}
    machine_overrides = set(original[2].split(";")) - {""}

    # Protect author settings against process preset resolution.
    process_overrides.update(
        key for key in preserved
        if classify(key) == "process" and key in result
    )

    # Protect trusted machine settings against preset resolution.
    machine_overrides.update(
        key for key in target
        if classify(key) == "machine" and key in result
    )

    # Preserve trusted filament calibration.
    filament_overrides.update(
        key for key in target
        if classify(key) == "filament" and key in result
    )

    # Keep target macros and executable integrations.
    for key in (
        "machine_start_gcode",
        "machine_end_gcode",
        "machine_pause_gcode",
        "change_filament_gcode",
        "before_layer_change_gcode",
        "layer_change_gcode",
        "time_lapse_gcode",
    ):
        if key in result:
            machine_overrides.add(key)

    for key in (
        "plugins",
        "slicing_pipeline_plugin",
        "post_process",
        "enable_arc_fitting",
    ):
        if key in result:
            process_overrides.add(key)

    result["different_settings_to_system"] = [
        ";".join(sorted(process_overrides)),
        ";".join(sorted(filament_overrides)),
        ";".join(sorted(machine_overrides)),
    ]

    # Preserve target preset identity and inheritance.
    for key in (
        "printer_settings_id",
        "print_settings_id",
        "filament_settings_id",
        "inherits_group",
        "default_print_profile",
        "default_filament_profile",
        "print_compatible_printers",
    ):
        if key in target:
            result[key] = deepcopy(target[key])
        else:
            result.pop(key, None)

    return result
