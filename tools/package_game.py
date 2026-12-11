"""Bundle the game and run the actual executable extracted from the archive."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tarfile
import tempfile
from urllib.request import urlopen
import zipfile


START = Path(__file__).with_name("game-start.txt")


def create_archive(binary: Path, folder: Path, platform: str) -> Path:
    folder.mkdir(parents=True, exist_ok=True)
    if platform == "windows":
        archive = folder / "condor-beta-windows-x64.zip"
        with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as bundle:
            bundle.write(binary, "condor-game.exe")
            bundle.write(START, "START.txt")
    else:
        archive = folder / "condor-beta-linux-x64.tar.gz"
        with tarfile.open(archive, "w:gz") as bundle:
            bundle.add(binary, arcname="condor-game")
            bundle.add(START, arcname="START.txt")
    return archive


def unpack(archive: Path, staging: Path) -> Path:
    if archive.suffix == ".zip":
        names = ["condor-game.exe", "START.txt"]
        with zipfile.ZipFile(archive) as bundle:
            if sorted(bundle.namelist()) != sorted(names):
                raise ValueError("Unexpected files in the Windows bundle")
            for name in names:
                (staging / name).write_bytes(bundle.read(name))
    else:
        names = ["condor-game", "START.txt"]
        with tarfile.open(archive, "r:gz") as bundle:
            if sorted(bundle.getnames()) != sorted(names):
                raise ValueError("Unexpected files in the Linux bundle")
            bundle.extractall(staging, filter="data")
    return staging / names[0]


def verify_executable(binary: Path) -> None:
    with subprocess.Popen(
        [str(binary), "--port", "0"],
        cwd=binary.parent,
        env={**os.environ, "PATH": str(binary.parent)},
        stdout=subprocess.PIPE,
        text=True,
    ) as process:
        try:
            address = process.stdout.readline().strip()
            if not address.startswith("http://127.0.0.1:"):
                raise RuntimeError(f"Unexpected game address: {address!r}")
            with urlopen(f"{address}/", timeout=5) as response:
                if b"CONDOR" not in response.read():
                    raise RuntimeError("The bundled page is missing")
            with urlopen(f"{address}/api/missions", timeout=5) as response:
                missions = {item["id"] for item in json.load(response)}
            if not {"tutorial", "daily"}.issubset(missions):
                raise RuntimeError(f"Missing beta scenarios: {missions}")
        finally:
            process.terminate()
            process.wait(timeout=5)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("platform", choices=("linux", "windows"))
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    archive = create_archive(args.binary, args.output, args.platform)
    with tempfile.TemporaryDirectory(prefix="condor-beta-") as directory:
        verify_executable(unpack(archive, Path(directory)))
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    archive.with_name(archive.name + ".sha256").write_text(
        f"{digest}  {archive.name}\n", encoding="ascii"
    )
    print(f"Verified game launch without Rust in PATH: {archive}")


if __name__ == "__main__":
    main()
