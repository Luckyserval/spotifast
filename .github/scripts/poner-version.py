"""Pone la versión del fork en Cargo.toml y Cargo.lock solo para compilar.

En el repositorio queda la del original, para que unir sus versiones no
choque siempre en esa línea.
"""

import re
import sys
from pathlib import Path

version = sys.argv[1]
if not re.fullmatch(r"\d+\.\d+\.\d+", version):
    sys.exit(f"Versión no válida: {version}")
for name, pattern in (
    ("Cargo.toml", r'(?m)\A((?:.*\n)*?version = ")[^"]+(")'),
    ("Cargo.lock", r'(name = "spotifast"\r?\nversion = ")[^"]+(")'),
):
    path = Path(name)
    text, count = re.subn(pattern, rf"\g<1>{version}\g<2>", path.read_bytes().decode(), count=1)
    if count != 1:
        sys.exit(f"No encuentro la versión en {name}")
    path.write_bytes(text.encode())
