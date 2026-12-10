"""Known slicer configuration enum translations."""

ENUM_ALIASES = {
    "ensure_vertical_shell_thickness": {
        "enabled": "ensure_all",
    },
}


def normalize_enum(key, value):
    aliases = ENUM_ALIASES.get(key, {})

    if isinstance(value, list):
        return [
            normalize_enum(key, item)
            for item in value
        ]

    if isinstance(value, str):
        return aliases.get(value, value)

    return value
