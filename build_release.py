"""Rebuild the release exe (Tauri bundle) with VS build tools' cmake in PATH.

After a successful build, also drops a copy onto the Desktop as
`KeyPath Companion.exe` so the standalone binary is one double-click
away without digging through `src-tauri\target\release`.
"""
import os, shutil, subprocess, sys

cmake_dir = r"C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin"
node_dir  = r"C:\nvm4w\nodejs"
env = os.environ.copy()
env["PATH"] = (
    r"C:\Users\tobiasgr\.cargo\bin;" + node_dir + ";" + cmake_dir + ";"
    + env.get("PATH", "")
)
cwd = r"C:\Users\tobiasgr\Desktop\wcl_hover\rs"
cmd = [os.path.join(node_dir, "npm.cmd"), "run", "tauri", "--", "build"]
rc = subprocess.run(cmd, cwd=cwd, env=env).returncode
if rc != 0:
    sys.exit(rc)

# Drop the built binary onto the Desktop so the user can launch it
# directly without navigating into the target directory.
src = os.path.join(cwd, r"src-tauri\target\release\wcl-checker.exe")
desktop = os.path.join(os.environ["USERPROFILE"], "Desktop")
dst = os.path.join(desktop, "KeyPath Companion.exe")
try:
    shutil.copy2(src, dst)
    print(f"copied -> {dst}")
except PermissionError as e:
    # Usual cause: the copied exe is currently running. Caller can kill
    # it and re-run; we still exit 0 because the actual build succeeded.
    print(f"desktop copy failed (running?): {e}", file=sys.stderr)
sys.exit(0)
