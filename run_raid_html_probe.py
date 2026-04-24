import os, subprocess, sys
cmake_dir = r"C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin"
env = os.environ.copy()
env["PATH"] = r"C:\Users\tobiasgr\.cargo\bin;" + cmake_dir + ";" + env.get("PATH", "")
cwd = r"C:\Users\tobiasgr\Desktop\wcl_hover\rs\src-tauri"
cmd = [r"C:\Users\tobiasgr\.cargo\bin\cargo.exe", "run", "--quiet",
       "--example", "probe_raid_html", "--"]
sys.exit(subprocess.run(cmd, cwd=cwd, env=env).returncode)
