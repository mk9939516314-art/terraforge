#!/usr/bin/env python3
"""Build a signed APK without the Android NDK/Gradle.
Needs: rustc with Android std, lld, llvm, aapt2, zipalign, apksigner, android.jar, KEYSTORE/KSPASS env."""
import os, re, shutil, subprocess, pathlib, zipfile
ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "target/apk"
JAR = "/usr/lib/android-sdk/platforms/android-23/android.jar"
ABIS = {"arm64-v8a": ("aarch64-linux-android", "aarch64-linux-android28"),
        "armeabi-v7a": ("armv7-linux-androideabi", "armv7a-linux-androideabi28"),
        "x86_64": ("x86_64-linux-android", "x86_64-linux-android28")}
def run(*a, **k): return subprocess.run(a, check=True, **k)
MATH = re.compile(r"^(a?(sin|cos|tan)h?|atan2|sincos|exp(2|m1)?|log(2|10|1p)?|pow|cbrt|hypot|fmod|fdim|fma|fmin|fmax|floor|ceil|round|roundeven|trunc|rint|sqrt|ldexp|[lt]gamma(_r)?|erfc?)f?$")
def lib_of(s):
    if MATH.match(s): return "m"
    if s.startswith(("ANative", "ALooper", "AInput", "AConfig", "AAsset", "AMotion")): return "android"
    if s.startswith("__android_log"): return "log"
    if s in ("dlopen", "dlsym", "dlclose", "dlerror", "dladdr", "dl_iterate_phdr"): return "dl"
    return "c"
def stubs(d, triple, syms):
    d.mkdir(parents=True, exist_ok=True)
    for lib in ("c", "m", "dl", "log", "android", "unwind"):
        names = sorted(s for s in syms if lib_of(s) == lib and not s.startswith("_Unwind_"))
        if lib == "unwind": names = sorted(s for s in syms if s.startswith("_Unwind_"))
        asm = d / f"{lib}.s"
        asm.write_text(".text\n" + "".join(f".globl {n}\n.type {n},%function\n{n}:\n .byte 0,0,0,0\n" for n in names))
        obj = d / f"{lib}.o"
        run("clang" if shutil.which("clang") else "llvm-mc", *(["--target=" + triple, "-c", str(asm), "-o", str(obj)] if shutil.which("clang") else ["--triple=" + triple, "--filetype=obj", str(asm), "-o", str(obj)]))
        if lib == "unwind": run("llvm-ar", "rcs", str(d / "libunwind.a"), str(obj))
        else: run("ld.lld", "-shared", "-soname", f"lib{lib}.so", "-o", str(d / f"lib{lib}.so"), str(obj))
shutil.rmtree(OUT, ignore_errors=True)
for abi, (target, triple) in ABIS.items():
    d = OUT / "stubs" / abi
    env = dict(os.environ)
    key = "CARGO_TARGET_" + target.upper().replace("-", "_")
    env[key + "_LINKER"] = "ld.lld"
    env[key + "_RUSTFLAGS"] = f"-Lnative={d} -Clink-arg=-zmax-page-size=16384 -Clink-arg=-zdefs"
    syms = set()
    # Link repeatedly, adding each missing symbol to the matching stub library.
    for _ in range(40):
        stubs(d, triple, syms)
        shutil.rmtree(ROOT / "android/rust/target" / target / "release/deps", ignore_errors=True)
        r = subprocess.run(["cargo", "build", "--release", "--target", target], cwd=ROOT / "android/rust", env=env, capture_output=True, text=True)
        if r.returncode == 0: break
        new = set(re.findall(r"undefined symbol: ([A-Za-z0-9_]+)", r.stderr)) - syms
        if not new: raise SystemExit(r.stderr[-4000:])
        syms |= new
    else: raise SystemExit("link did not converge")
    print(abi, "linked;", len(syms), "system symbols")
    (OUT / "lib" / abi).mkdir(parents=True)
    shutil.copy(ROOT / "android/rust/target" / target / "release/libterraforge.so", OUT / "lib" / abi)
manifest = (ROOT / "android/app/src/main/AndroidManifest.xml").read_text()
manifest = manifest.replace('<manifest ', '<manifest package="com.terraforge.game" android:versionCode="3" android:versionName="0.3" ').replace(
    '<application ', '<uses-sdk android:minSdkVersion="28" android:targetSdkVersion="36"/>\n    <application android:extractNativeLibs="true" ')
manifest = manifest.replace(' android:version="0x401000"', '')
(OUT / "AndroidManifest.xml").write_text(manifest)
run("aapt2", "link", "-I", JAR, "--manifest", str(OUT / "AndroidManifest.xml"), "-o", str(OUT / "base.apk"))
with zipfile.ZipFile(OUT / "base.apk", "a", zipfile.ZIP_DEFLATED) as z:
    for f in (OUT / "lib").rglob("*.so"): z.write(f, f.relative_to(OUT))
run("zipalign", "-f", "4", str(OUT / "base.apk"), str(OUT / "aligned.apk"))
(ROOT / "dist").mkdir(exist_ok=True)
apk = ROOT / "dist/TerraForge.apk"
run("apksigner", "sign", "--ks", os.environ["KEYSTORE"], "--ks-pass", "env:KSPASS", "--out", str(apk), str(OUT / "aligned.apk"))
run("apksigner", "verify", "--verbose", str(apk))
