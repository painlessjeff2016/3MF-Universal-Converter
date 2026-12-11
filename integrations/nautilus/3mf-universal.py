"""Nautilus 43+ menu provider; conversion runs outside the file manager."""
import subprocess
from pathlib import Path
from gi.repository import GObject, Nautilus

HELPER = "/usr/share/3mf-universal-converter/nautilus-helper.py"

class UniversalConverter(GObject.GObject, Nautilus.MenuProvider):
    __gtype_name__ = "Universal3MFConverter"
    def get_file_items(self, *args):
        files = args[-1]
        paths = [f.get_location().get_path() for f in files]
        if not paths or any(not p or not p.lower().endswith(".3mf") or
                            not Path(p).is_file() for p in paths):
            return []
        root = Nautilus.MenuItem(name="UniversalConverter::root", label="3MF Universal Converter")
        menu = Nautilus.Menu()
        for key, label, command in (
            ("convert", "Convert 3MF", paths),
            ("reference", "Choose printer reference", ["--configure"]),
            ("preferences", "Conversion preferences", ["--preferences"]),
        ):
            item = Nautilus.MenuItem(name="UniversalConverter::" + key, label=label)
            item.connect("activate", self.launch, command)
            menu.append_item(item)
        root.set_submenu(menu)
        return [root]

    def launch(self, _item, command):
        subprocess.Popen(["python3", HELPER, *command], start_new_session=True)
