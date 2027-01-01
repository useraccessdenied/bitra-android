"""Run host-only codec and file service tests with synthetic inputs."""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile


def run(*args):
    subprocess.run(args, check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--codec-only", action="store_true", help="run just the C++ SSC tests")
    args = parser.parse_args()
    os.chdir(Path(__file__).resolve().parents[1])
    with tempfile.TemporaryDirectory(dir=Path.cwd()) as temp:
        out = Path(temp)
        os.environ["TMPDIR"] = temp
        run(os.getenv("CXX", "c++"), "-std=c++17", "-Wall", "-Wextra", "-Werror",
            "Protocol.cpp", "tests/protocol_test.cpp", "-o", out / "protocol")
        run(out / "protocol")
        print("SSC codec, fusion and motion tests passed", flush=True)
        if args.codec_only:
            return
        rust = [os.getenv("RUSTC", "rustc"), "--edition=2024", "-L", out]
        for subdir, name in (("wire", "hexagonrpc_wire"), ("hexagonfs", "hexagonfs"),
                             ("sys", "hexagonrpc_sys")):
            opts = [*rust, f"rpc/{subdir}/lib.rs", "--crate-name", name]
            if subdir == "sys":
                opts.extend(["--extern", f"hexagonrpc_wire={out}/libhexagonrpc_wire.rlib"])
            run(*opts, "--test", "-o", out / subdir)
            run(out / subdir, "--quiet")
            run(*opts, "--crate-type=rlib", "-o", out / f"lib{name}.rlib")
        run(*rust, "--test", "tests/registry_test.rs",
            "--extern", f"hexagonrpc_wire={out}/libhexagonrpc_wire.rlib",
            "--extern", f"hexagonfs={out}/libhexagonfs.rlib",
            "--extern", f"hexagonrpc_sys={out}/libhexagonrpc_sys.rlib",
            "-o", out / "registry")
        run(out / "registry")


if __name__ == "__main__":
    main()
