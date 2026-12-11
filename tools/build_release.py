from __future__ import annotations

import argparse
import os
import shutil
import subprocess
import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
ARM_TARGET = "thumbv7em-none-eabihf"
LAYOUTS = ("ANSI",)


def run(*command: str) -> None:
    print("+", subprocess.list2cmdline(command), flush=True)
    subprocess.run(command, cwd=ROOT, check=True)


def output(command: str, *arguments: str) -> str:
    return subprocess.check_output(
        (command, *arguments), cwd=ROOT, text=True
    ).strip()


def rust_host() -> str:
    for line in output("rustc", "-vV").splitlines():
        if line.startswith("host: "):
            return line.removeprefix("host: ")
    raise RuntimeError("rustc did not report its host triple")


def llvm_objcopy() -> Path:
    sysroot = Path(output("rustc", "--print", "sysroot"))
    path = sysroot / "lib" / "rustlib" / rust_host() / "bin" / "llvm-objcopy"
    if sys.platform == "win32":
        path = path.with_suffix(".exe")
    if not path.is_file():
        raise RuntimeError(
            "llvm-tools-preview is missing; run: rustup component add llvm-tools-preview"
        )
    return path


ARTIFACT_DIRECTORY = ROOT / "target" / "release-artifacts"
FIRMWARE_DIRECTORY = ROOT / "firmware"
HALVES = (("left", "Left"), ("right", "Right"))


def uf2_path(layout: str, half: str) -> Path:
    return FIRMWARE_DIRECTORY / f"NocFreeDirect_{layout}_{half}.uf2"


def dongle_uf2_path() -> Path:
    return FIRMWARE_DIRECTORY / "NocFreeDirect_Dongle.uf2"


def build_binary(
    binary: str, features: tuple[str, ...], objcopy: Path, uf2: Path, nrfutil: str | None
) -> None:
    run(
        "cargo",
        "clippy",
        "--release",
        "--target",
        ARM_TARGET,
        "--bin",
        binary,
        *features,
        "--",
        "-D",
        "warnings",
    )
    run("cargo", "build", "--release", "--target", ARM_TARGET, "--bin", binary, *features)
    ARTIFACT_DIRECTORY.mkdir(parents=True, exist_ok=True)
    uf2.parent.mkdir(parents=True, exist_ok=True)
    application = ARTIFACT_DIRECTORY / f"{uf2.stem}.bin"
    run(
        str(objcopy),
        "-O",
        "binary",
        str(ROOT / "target" / ARM_TARGET / "release" / binary),
        str(application),
    )
    run(sys.executable, "-B", str(ROOT / "tools" / "nocfree_uf2.py"), str(application), str(uf2))
    if nrfutil is not None:
        package = ARTIFACT_DIRECTORY / f"{uf2.stem}_DFU.zip"
        package.unlink(missing_ok=True)
        run(
            nrfutil,
            "dfu",
            "genpkg",
            "--application",
            str(application),
            "--dev-type",
            "82",
            "--dfu-ver",
            "0.5",
            "--sd-req",
            "0xFFFE",
            str(package),
        )


def build_layout(layout: str, host: str, objcopy: Path, nrfutil: str) -> None:
    features = (
        "--no-default-features",
        "--features",
        f"layout-{layout.lower()}",
    )
    run("cargo", "test", "--target", host, "--package", "nocfree-and-rust", *features)
    run("cargo", "clippy", "--target", host, "--lib", *features, "--", "-D", "warnings")
    for binary, half in HALVES:
        build_binary(binary, features, objcopy, uf2_path(layout, half), nrfutil)
    print(f"NocFree Direct {layout} release verification passed", flush=True)


def build_dongle(objcopy: Path, nrfutil: str) -> None:
    features = ("--no-default-features", "--features", "layout-jis")
    build_binary("dongle", features, objcopy, dongle_uf2_path(), nrfutil)
    print("NocFree Direct dongle release verification passed", flush=True)


def main() -> None:
    parser = argparse.ArgumentParser(
        description="Build and verify NocFree Direct firmware on Windows, macOS, or Linux"
    )
    parser.add_argument("--layout", choices=LAYOUTS, default="ANSI")
    parser.add_argument(
        "--dongle",
        action="store_true",
        help="also build the USB dongle UF2",
    )
    arguments = parser.parse_args()

    for command in ("cargo", "rustc"):
        if shutil.which(command) is None:
            parser.error(f"{command} was not found on PATH")
    nrfutil = shutil.which("adafruit-nrfutil")
    if nrfutil is None:
        parser.error(
            "adafruit-nrfutil was not found; install it with: "
            f"{sys.executable} -m pip install adafruit-nrfutil"
        )

    local_libclang = ROOT / ".tools" / "llvm" / "bin"
    if sys.platform == "win32" and local_libclang.is_dir():
        os.environ.setdefault("LIBCLANG_PATH", str(local_libclang))

    run("cargo", "fmt", "--package", "nocfree-and-rust", "--", "--check")
    host = rust_host()
    objcopy = llvm_objcopy()
    build_layout(arguments.layout, host, objcopy, nrfutil)
    if arguments.dongle:
        build_dongle(objcopy, nrfutil)
    run(
        sys.executable,
        "-B",
        "-m",
        "unittest",
        "discover",
        "-s",
        "tools",
        "-p",
        "test_*.py",
    )


if __name__ == "__main__":
    main()
