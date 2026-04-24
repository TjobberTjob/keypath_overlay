import os, subprocess, sys
env = os.environ.copy()
cmake_dir = r"C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin"
env["PATH"] = r"C:\Users\tobiasgr\.cargo\bin;" + cmake_dir + ";" + env.get("PATH", "")
env["WCL_DUMP"] = "1"
cwd = r"C:\Users\tobiasgr\Desktop\wcl_hover\rs\src-tauri"
region = sys.argv[3] if len(sys.argv) > 3 else "eu"
realm  = sys.argv[4] if len(sys.argv) > 4 else "twisting-nether"
name   = sys.argv[2] if len(sys.argv) > 2 else "tjaladin"
mode   = sys.argv[1] if len(sys.argv) > 1 else "mplus"
cmd = [r"C:\Users\tobiasgr\.cargo\bin\cargo.exe", "run", "--quiet",
       "--example", "probe_scrape", "--",
       region, realm, name, mode]
sys.exit(subprocess.run(cmd, cwd=cwd, env=env).returncode)
