"""Pack Pitu's pixel fingerprints and font-region hints without screenshots or text."""
import json
import re
import sys
from pathlib import Path


def pack(source, destination):
    screens = json.loads(Path(source).read_text(encoding="utf-8"))["screens"]
    packed = {}
    for key, rows in screens.items():
        if not re.fullmatch(r"[1-9]\d*x[1-9]\d*:[0-9a-f]{64}", key):
            raise ValueError("Invalid screenshot fingerprint")
        fields = []
        for font, kind, x, y, right, bottom in rows:
            if kind not in ("han", "number", "mixed", "latin") or not isinstance(font, str):
                raise ValueError("Invalid font annotation")
            if right > x and bottom > y:
                fields.append(dict(font=font, kind=kind, x=x, y=y, w=right-x, h=bottom-y))
        if fields:
            packed[key] = fields
    Path(destination).write_text(json.dumps(packed, separators=(",", ":")), encoding="utf-8")
    print("Pixel profiles", len(packed), "regions", sum(map(len, packed.values())))


if __name__ == "__main__":
    pack(*sys.argv[1:])
