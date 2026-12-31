#!/usr/bin/env python3
"""build_mesa.py : cross-build Mesa (freedreno GL + turnip Vulkan, msm KMD) for bitra's Android vendor partition.

Source: the ROM tree's external/mesa3d.  Toolchain: NDK in android/mesa-build/ndk, meson/mako/pyyaml in
android/mesa-build/venv, glslangValidator from the ROM's host out.  Platform libraries are Mesa's android stubs; the real
ones are used on the device.  Output: device/realme/bitra-mainline/mesa/prebuilt/lib64 (picked up by device.mk).
Stdlib Python.
"""
import os, shutil, subprocess, sys
from pathlib import Path

A = Path(__file__).resolve().parent.parent
TREE = A / "roms/lineageos/a17"
W = A / "mesa-build"
OUT = TREE / "device/realme/bitra-mainline/mesa/prebuilt/lib64"
API = 35


def main():
    ndk = next((W / "ndk").glob("android-ndk-*"))
    tc = ndk / "toolchains/llvm/prebuilt/linux-x86_64/bin"
    build, inst = W / "build", W / "install"
    cross = W / "android-aarch64.cross"
    cross.write_text(f"""[binaries]
c = '{tc}/aarch64-linux-android{API}-clang'
cpp = '{tc}/aarch64-linux-android{API}-clang++'
ar = '{tc}/llvm-ar'
strip = '{tc}/llvm-strip'
ranlib = '{tc}/llvm-ranlib'
pkg-config = ['env', 'PKG_CONFIG_LIBDIR={W}/libdrm/lib/pkgconfig', '/usr/bin/pkg-config']

[built-in options]
cpp_link_args = ['-static-libstdc++']

[host_machine]
system = 'android'
cpu_family = 'aarch64'
cpu = 'armv8-a'
endian = 'little'
""")
    glslang = next(TREE.glob("out/host/linux-x86/**/glslangValidator"))
    path = f"{W}/venv/bin:{glslang.parent}:{TREE}/prebuilts/build-tools/linux-x86/bin:" + os.environ["PATH"]
    env = dict(os.environ, PATH=path)
    opts = ["--cross-file", str(cross), "--prefix", "/vendor", "--libdir", "lib64", "--buildtype", "release", "--strip", "-Dplatforms=android", f"-Dplatform-sdk-version={API}", "-Dandroid-stub=true", "-Dandroid-libbacktrace=disabled",
            "-Dgallium-drivers=freedreno", "-Dvulkan-drivers=freedreno", "-Dfreedreno-kmds=msm",
            "-Degl=enabled", "-Degl-native-platform=android", "-Dgles1=enabled", "-Dgles2=enabled", "-Dopengl=true",
            "-Dglx=disabled", "-Dgbm=disabled", "-Dllvm=disabled", "-Dxmlconfig=disabled", "-Dzstd=disabled",
            "-Degl-lib-suffix=_mesa", "-Dgles-lib-suffix=_mesa"]
    if not (W / "libdrm/lib/pkgconfig/libdrm.pc").exists():  # static libdrm from the ROM tree
        d = W / "build-libdrm"
        subprocess.run([f"{W}/venv/bin/meson", "setup", str(d), str(TREE / "external/libdrm"), "--cross-file", str(cross),
                        "--prefix", str(W / "libdrm"), "--libdir", "lib", "--buildtype", "release", "-Ddefault_library=static",
                        "-Dintel=disabled", "-Dradeon=disabled", "-Damdgpu=disabled", "-Dnouveau=disabled", "-Dvmwgfx=disabled",
                        "-Dfreedreno=enabled", "-Dtests=false", "-Dman-pages=disabled", "-Dvalgrind=disabled", "-Dcairo-tests=disabled"],
                       check=True, env=env)
        subprocess.run([f"{W}/venv/bin/meson", "install", "-C", str(d)], check=True, env=env)
    if not (build / "build.ninja").exists():
        subprocess.run([f"{W}/venv/bin/meson", "setup", str(build), str(TREE / "external/mesa3d")] + opts, check=True, env=env)
    subprocess.run([f"{W}/venv/bin/meson", "compile", "-C", str(build)], check=True, env=env)
    shutil.rmtree(inst, ignore_errors=True)
    subprocess.run([f"{W}/venv/bin/meson", "install", "-C", str(build), "--destdir", str(inst)], check=True, env=env,
                   stdout=subprocess.DEVNULL)
    OUT.mkdir(parents=True, exist_ok=True)
    found = {p.name: p for p in inst.rglob("*.so")}
    wanted = {"libEGL_mesa.so": "libEGL_mesa.so", "libGLESv1_CM_mesa.so": "libGLESv1_CM_mesa.so",
              "libGLESv2_mesa.so": "libGLESv2_mesa.so", "libgallium_dri.so": "libgallium_dri.so",
              "libvulkan_freedreno.so": "vulkan.freedreno.so"}
    missing = [s for s in wanted if s not in found]
    if missing:
        sys.exit("not built: %s; have %s" % (missing, sorted(found)))
    for src, dst in wanted.items():
        shutil.copy2(found[src], OUT / dst)
        subprocess.run([f"{tc}/llvm-readelf", "-d", str(OUT / dst)], check=True, stdout=sys.stdout)


main()
