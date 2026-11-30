"""Install the candidate wheel offline and exercise the installed CLI."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def main(directory):
    wheel, = Path(directory).glob("*.whl")
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        env = {
            **os.environ,
            "UV_TOOL_DIR": str(root / "tools"),
            "UV_TOOL_BIN_DIR": str(root / "bin"),
            "XDG_CONFIG_HOME": str(root / "config"),
        }
        subprocess.run(
            ["uv", "tool", "install", "--offline", "--no-index", str(wheel.resolve())],
            cwd=root, env=env, check=True,
        )
        binary = root / "bin" / "p2000"
        schema = json.loads(subprocess.check_output([binary, "schema"], cwd=root, env=env))
        if schema["name"] != "p2000" or schema["version"] != wheel.name.split("-")[1]:
            raise ValueError("Installed command and wheel metadata disagree")
        regions = json.loads(subprocess.check_output([binary, "regions"], cwd=root, env=env))
        if {"slug": "utrecht", "name": "Utrecht"} not in regions:
            raise ValueError("Installed command did not return the Utrecht region")


if __name__ == "__main__":
    main(sys.argv[1])
